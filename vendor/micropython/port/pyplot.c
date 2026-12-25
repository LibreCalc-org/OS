// SPDX-License-Identifier: GPL-3.0-only
// This only collects what to draw: show() draws it in apps/python/src/plot.rs.
#include <math.h>
#include <string.h>
#include "py/runtime.h"
#include "lc_port.h"

MP_REGISTER_ROOT_POINTER(struct _lc_plot_item *lc_plot_items);

static struct {
    size_t count, capacity;
    float xmin, xmax, ymin, ymax;
    uint8_t palette;
    bool show, axes, grid, automatic;
} store;

// matplotlib's default colors.
static const uint32_t palette[] = {
    0x1F77B4, 0xFF7F0E, 0x2CA02C, 0xD62728, 0x9467BD, 0x8C564B, 0xE377C2, 0x7F7F7F, 0xBCBD22, 0x17BECF,
};

void lc_pyplot_reset_state(void) {
    MP_STATE_VM(lc_plot_items) = NULL;
    store.count = store.capacity = 0;
    store.xmin = store.ymin = 0;
    store.xmax = store.ymax = 1;
    store.palette = 0;
    store.show = store.grid = false;
    store.axes = store.automatic = true;
}

static lc_plot_item *add(uint8_t kind, uint16_t color) {
    if (store.count == store.capacity) {
        size_t capacity = store.capacity ? store.capacity * 2 : 16;
        MP_STATE_VM(lc_plot_items) = m_renew(lc_plot_item, MP_STATE_VM(lc_plot_items), store.capacity, capacity);
        store.capacity = capacity;
    }
    lc_plot_item *item = &MP_STATE_VM(lc_plot_items)[store.count++];
    *item = (lc_plot_item) { .kind = kind, .color = color, .text = MP_OBJ_NULL };
    return item;
}

static uint16_t color_from(mp_map_t *kw_args, mp_obj_t fallback) {
    mp_map_elem_t *elem = mp_map_lookup(kw_args, MP_OBJ_NEW_QSTR(MP_QSTR_color), MP_MAP_LOOKUP);
    if (elem == NULL) {
        elem = mp_map_lookup(kw_args, MP_OBJ_NEW_QSTR(MP_QSTR_c), MP_MAP_LOOKUP);
    }
    if (elem != NULL) {
        return lc_color_from(elem->value, 1);
    }
    if (fallback != MP_OBJ_NULL) {
        return lc_color_from(fallback, 1);
    }
    uint32_t rgb = palette[store.palette++ % MP_ARRAY_SIZE(palette)];
    return (rgb >> 8 & 0xF800) | (rgb >> 5 & 0x07E0) | (rgb >> 3 & 0x001F);
}

static size_t values_of(mp_obj_t arg, mp_obj_t **items) {
    if (mp_obj_is_int(arg) || mp_obj_is_float(arg) || mp_obj_is_bool(arg)) {
        *items = m_new(mp_obj_t, 1);
        (*items)[0] = arg;
        return 1;
    }
    if (!mp_obj_is_type(arg, &mp_type_list) && !mp_obj_is_type(arg, &mp_type_tuple)) {
        arg = mp_call_function_1(MP_OBJ_FROM_PTR(&mp_type_list), arg);
    }
    size_t length;
    mp_obj_get_array(arg, &length, items);
    return length;
}

// Values the length of x, or one for all of them.
static size_t values_matching(mp_obj_t arg, size_t length, mp_obj_t **items) {
    size_t count = values_of(arg, items);
    if (count == 0 || (count != 1 && count != length)) {
        mp_raise_ValueError(MP_ERROR_TEXT("shape mismatch"));
    }
    return count;
}

static float value(mp_obj_t *items, size_t count, size_t index) {
    return (float)mp_obj_get_float(items[count == 1 ? 0 : index]);
}

static void include(float *low, float *high, float v) {
    if (isfinite(v)) {
        *low = v < *low ? v : *low;
        *high = v > *high ? v : *high;
    }
}

static void widen(float *low, float *high) {
    if (*low > *high) {
        *low = 0;
        *high = 1;
    } else if (*low == *high) {
        float margin = fabsf(*low) * 1e-5f; // adding 1 to a large float may do nothing
        margin = margin > 1 ? margin : 1;
        *low -= margin;
        *high += margin;
    } else {
        float margin = (*high - *low) / 20; // matplotlib's 5 %
        *low -= margin;
        *high += margin;
    }
}

static void update_range(void) {
    if (!store.automatic) {
        return;
    }
    float xmin = INFINITY, xmax = -INFINITY, ymin = INFINITY, ymax = -INFINITY;
    const lc_plot_item *items = MP_STATE_VM(lc_plot_items);
    for (size_t i = 0; i < store.count; i++) {
        const lc_plot_item *item = &items[i];
        if (item->kind == LC_PLOT_RECT) {
            include(&xmin, &xmax, item->a);
            include(&xmin, &xmax, item->b);
            include(&ymin, &ymax, item->c);
            include(&ymin, &ymax, item->d);
        } else {
            include(&xmin, &xmax, item->a);
            include(&ymin, &ymax, item->b);
            if (item->kind == LC_PLOT_SEGMENT || item->kind == LC_PLOT_ARROW) {
                include(&xmin, &xmax, item->c);
                include(&ymin, &ymax, item->d);
            }
        }
    }
    widen(&xmin, &xmax);
    widen(&ymin, &ymax);
    store.xmin = xmin;
    store.xmax = xmax;
    store.ymin = ymin;
    store.ymax = ymax;
}

static mp_obj_t pyplot_init(void) {
    lc_pyplot_reset_state();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(pyplot_init_obj, pyplot_init);

static mp_obj_t pyplot_arrow(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    if (n_args > 4) {
        mp_raise_TypeError(MP_ERROR_TEXT("arrow() takes 4 positional arguments"));
    }
    float x = mp_obj_get_float(args[0]), y = mp_obj_get_float(args[1]);
    float dx = mp_obj_get_float(args[2]), dy = mp_obj_get_float(args[3]);
    mp_map_elem_t *width = mp_map_lookup(kw_args, MP_OBJ_NEW_QSTR(MP_QSTR_head_width), MP_MAP_LOOKUP);
    float head_width = width == NULL ? 0 : mp_obj_get_float(width->value);
    lc_plot_item *item = add(LC_PLOT_ARROW, color_from(kw_args, MP_OBJ_NULL));
    item->a = x;
    item->b = y;
    item->c = x + dx;
    item->d = y + dy;
    item->e = head_width;
    store.show = true;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(pyplot_arrow_obj, 4, pyplot_arrow);

// axis("on" | "off" | "auto" | bool | [xmin, xmax, ymin, ymax]): the limits.
static mp_obj_t pyplot_axis(size_t n_args, const mp_obj_t *args) {
    if (n_args == 1) {
        mp_obj_t arg = args[0];
        if (mp_obj_is_str(arg)) {
            const char *mode = mp_obj_str_get_str(arg);
            if (strcmp(mode, "on") == 0) {
                store.axes = true;
            } else if (strcmp(mode, "off") == 0) {
                store.axes = false;
            } else if (strcmp(mode, "auto") == 0) {
                store.axes = store.automatic = true;
            } else {
                mp_raise_ValueError(MP_ERROR_TEXT("Unrecognized string given to axis; try 'on', 'off' or 'auto'"));
            }
        } else if (mp_obj_is_bool(arg)) {
            store.axes = mp_obj_is_true(arg);
        } else if (mp_obj_is_type(arg, &mp_type_list) || mp_obj_is_type(arg, &mp_type_tuple)) {
            mp_obj_t *items;
            mp_obj_get_array_fixed_n(arg, 4, &items);
            store.xmin = mp_obj_get_float(items[0]);
            store.xmax = mp_obj_get_float(items[1]);
            store.ymin = mp_obj_get_float(items[2]);
            store.ymax = mp_obj_get_float(items[3]);
            if (store.xmin == store.xmax) {
                widen(&store.xmin, &store.xmax);
            }
            if (store.ymin == store.ymax) {
                widen(&store.ymin, &store.ymax);
            }
            store.automatic = false;
        } else {
            mp_raise_TypeError(MP_ERROR_TEXT("the first argument to axis() must be an iterable of the form [xmin, xmax, ymin, ymax]"));
        }
    }
    store.show = true;
    update_range();
    mp_obj_t limits[4] = {
        mp_obj_new_float(store.xmin), mp_obj_new_float(store.xmax),
        mp_obj_new_float(store.ymin), mp_obj_new_float(store.ymax),
    };
    return mp_obj_new_tuple(4, limits);
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(pyplot_axis_obj, 0, 1, pyplot_axis);

static void add_rect(float left, float right, float bottom, float height, uint16_t color) {
    lc_plot_item *item = add(LC_PLOT_RECT, color);
    item->a = left;
    item->b = right;
    item->c = height < 0 ? bottom : bottom + height;
    item->d = height < 0 ? bottom + height : bottom;
}

static mp_obj_t pyplot_bar(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    if (n_args > 4) {
        mp_raise_TypeError(MP_ERROR_TEXT("bar() takes from 2 to 4 positional arguments"));
    }
    store.show = true;
    mp_obj_t *x, *heights, *widths, *bottoms;
    size_t count = values_of(args[0], &x);
    if (count == 0) {
        return mp_const_none;
    }
    size_t height_count = values_matching(args[1], count, &heights);
    mp_obj_t default_width = mp_obj_new_float(0.8), default_bottom = MP_OBJ_NEW_SMALL_INT(0);
    size_t width_count = values_matching(n_args > 2 ? args[2] : default_width, count, &widths);
    size_t bottom_count = values_matching(n_args > 3 ? args[3] : default_bottom, count, &bottoms);
    uint16_t color = color_from(kw_args, MP_OBJ_NULL);
    for (size_t i = 0; i < count; i++) {
        float center = value(x, count, i), width = value(widths, width_count, i);
        add_rect(center - width / 2, center + width / 2, value(bottoms, bottom_count, i), value(heights, height_count, i), color);
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(pyplot_bar_obj, 2, pyplot_bar);

static mp_obj_t pyplot_grid(size_t n_args, const mp_obj_t *args) {
    store.grid = n_args == 0 ? !store.grid : mp_obj_is_true(args[0]);
    store.show = true;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(pyplot_grid_obj, 0, 1, pyplot_grid);

// hist(x, bins=10, color=): bins is a count, or the edges in increasing order.
static mp_obj_t pyplot_hist(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    if (n_args > 2) {
        mp_raise_TypeError(MP_ERROR_TEXT("hist() takes from 1 to 2 positional arguments"));
    }
    store.show = true;
    mp_obj_t *x;
    size_t count = values_of(args[0], &x);
    if (count == 0) {
        return mp_const_none;
    }
    mp_map_elem_t *bins_kw = mp_map_lookup(kw_args, MP_OBJ_NEW_QSTR(MP_QSTR_bins), MP_MAP_LOOKUP);
    mp_obj_t bins = n_args > 1 ? args[1] : bins_kw != NULL ? bins_kw->value : MP_OBJ_NEW_SMALL_INT(10);
    size_t edge_count;
    float *edges;
    if (mp_obj_is_int(bins)) {
        mp_int_t bin_count = mp_obj_get_int(bins);
        if (bin_count < 1) {
            mp_raise_ValueError(MP_ERROR_TEXT("bins must be positive"));
        }
        // Their byte sizes below would wrap around.
        if ((size_t)bin_count > SIZE_MAX / sizeof(size_t) - 1) {
            m_malloc_fail(SIZE_MAX);
        }
        float low = INFINITY, high = -INFINITY;
        for (size_t i = 0; i < count; i++) {
            include(&low, &high, value(x, count, i));
        }
        if (low == high) {
            float margin = fabsf(low) * 1e-5f;
            margin = margin > 0.5f ? margin : 0.5f;
            low -= margin;
            high += margin;
        }
        edge_count = bin_count + 1;
        edges = m_new(float, edge_count);
        for (size_t i = 0; i < edge_count; i++) {
            edges[i] = low + (high - low) * i / bin_count;
        }
        edges[bin_count] = high; // rounding may leave the largest values out
    } else {
        mp_obj_t *items;
        edge_count = values_of(bins, &items);
        if (edge_count < 2) {
            mp_raise_ValueError(MP_ERROR_TEXT("bins need at least 2 edges"));
        }
        edges = m_new(float, edge_count);
        for (size_t i = 0; i < edge_count; i++) {
            edges[i] = mp_obj_get_float(items[i]);
        }
    }
    size_t *counts = m_new0(size_t, edge_count - 1);
    for (size_t i = 0; i < count; i++) {
        float v = value(x, count, i);
        for (size_t bin = 0; bin + 1 < edge_count; bin++) {
            bool last = bin + 2 == edge_count;
            if (v >= edges[bin] && (v < edges[bin + 1] || (last && v == edges[bin + 1]))) {
                counts[bin]++;
                break;
            }
        }
    }
    uint16_t color = color_from(kw_args, MP_OBJ_NULL);
    // add() may collect garbage, and the compiler may keep only pointers past the start of these.
    void *volatile in_use[2] = { edges, counts };
    for (size_t bin = 0; bin + 1 < edge_count; bin++) {
        add_rect(edges[bin], edges[bin + 1], 0, counts[bin], color);
    }
    (void)in_use[0], (void)in_use[1];
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(pyplot_hist_obj, 1, pyplot_hist);

// plot(y), plot(x, y), plot(x, y, color) or plot(y, color): a line through the points.
static mp_obj_t pyplot_plot(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    if (n_args > 3) {
        mp_raise_TypeError(MP_ERROR_TEXT("plot() takes from 1 to 3 positional arguments"));
    }
    store.show = true;
    mp_obj_t color_arg = MP_OBJ_NULL;
    if (n_args == 3 || (n_args == 2 && mp_obj_is_str(args[1]))) {
        color_arg = args[--n_args];
    }
    mp_obj_t *x = NULL, *y;
    size_t count = values_of(args[n_args - 1], &y);
    if (n_args == 2 && values_of(args[0], &x) != count) {
        mp_raise_ValueError(MP_ERROR_TEXT("x and y must have same first dimension"));
    }
    uint16_t color = color_from(kw_args, color_arg);
    float previous_x = 0, previous_y = 0;
    for (size_t i = 0; i < count; i++) {
        float px = x ? mp_obj_get_float(x[i]) : (float)i, py = mp_obj_get_float(y[i]);
        if (i > 0) {
            lc_plot_item *item = add(LC_PLOT_SEGMENT, color);
            item->a = previous_x;
            item->b = previous_y;
            item->c = px;
            item->d = py;
        } else if (count == 1) {
            lc_plot_item *item = add(LC_PLOT_DOT, color);
            item->a = px;
            item->b = py;
        }
        previous_x = px;
        previous_y = py;
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(pyplot_plot_obj, 1, pyplot_plot);

static mp_obj_t pyplot_scatter(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    if (n_args > 2) {
        mp_raise_TypeError(MP_ERROR_TEXT("scatter() takes 2 positional arguments"));
    }
    store.show = true;
    mp_obj_t *x, *y;
    size_t count = values_of(args[0], &x);
    if (values_of(args[1], &y) != count) {
        mp_raise_ValueError(MP_ERROR_TEXT("x and y must be the same size"));
    }
    uint16_t color = color_from(kw_args, MP_OBJ_NULL);
    for (size_t i = 0; i < count; i++) {
        lc_plot_item *item = add(LC_PLOT_DOT, color);
        item->a = mp_obj_get_float(x[i]);
        item->b = mp_obj_get_float(y[i]);
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(pyplot_scatter_obj, 2, pyplot_scatter);

static mp_obj_t pyplot_text(mp_obj_t x, mp_obj_t y, mp_obj_t text) {
    float px = mp_obj_get_float(x), py = mp_obj_get_float(y);
    mp_obj_str_get_str(text);
    lc_plot_item *item = add(LC_PLOT_LABEL, 0x0000);
    item->a = px;
    item->b = py;
    item->text = text;
    store.show = true;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_3(pyplot_text_obj, pyplot_text);

// Shows the figure until BACK or OK, then starts a new one, as matplotlib does.
static mp_obj_t pyplot_show(void) {
    if (!store.show) {
        return mp_const_none;
    }
    update_range();
    lc_plot plot = {
        .items = MP_STATE_VM(lc_plot_items), .count = store.count,
        .xmin = store.xmin, .xmax = store.xmax, .ymin = store.ymin, .ymax = store.ymax,
        .axes = store.axes, .grid = store.grid,
    };
    lc_plot_show(&plot);
    lc_pyplot_reset_state();
    lc_python_poll();
    mp_handle_pending(MP_HANDLE_PENDING_CALLBACKS_AND_EXCEPTIONS);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(pyplot_show_obj, pyplot_show);

const char *lc_plot_text(mp_obj_t text, size_t *length) {
    return mp_obj_str_get_data(text, length);
}

static const mp_rom_map_elem_t pyplot_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_matplotlib_dot_pyplot) },
    { MP_ROM_QSTR(MP_QSTR___init__), MP_ROM_PTR(&pyplot_init_obj) },
    { MP_ROM_QSTR(MP_QSTR_arrow), MP_ROM_PTR(&pyplot_arrow_obj) },
    { MP_ROM_QSTR(MP_QSTR_axis), MP_ROM_PTR(&pyplot_axis_obj) },
    { MP_ROM_QSTR(MP_QSTR_bar), MP_ROM_PTR(&pyplot_bar_obj) },
    { MP_ROM_QSTR(MP_QSTR_grid), MP_ROM_PTR(&pyplot_grid_obj) },
    { MP_ROM_QSTR(MP_QSTR_hist), MP_ROM_PTR(&pyplot_hist_obj) },
    { MP_ROM_QSTR(MP_QSTR_plot), MP_ROM_PTR(&pyplot_plot_obj) },
    { MP_ROM_QSTR(MP_QSTR_scatter), MP_ROM_PTR(&pyplot_scatter_obj) },
    { MP_ROM_QSTR(MP_QSTR_show), MP_ROM_PTR(&pyplot_show_obj) },
    { MP_ROM_QSTR(MP_QSTR_text), MP_ROM_PTR(&pyplot_text_obj) },
};
static MP_DEFINE_CONST_DICT(pyplot_globals, pyplot_globals_table);

const mp_obj_module_t lc_module_pyplot = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&pyplot_globals,
};

static const mp_rom_map_elem_t matplotlib_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_matplotlib) },
    { MP_ROM_QSTR(MP_QSTR_pyplot), MP_ROM_PTR(&lc_module_pyplot) },
};
static MP_DEFINE_CONST_DICT(matplotlib_globals, matplotlib_globals_table);

const mp_obj_module_t lc_module_matplotlib = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&matplotlib_globals,
};
MP_REGISTER_MODULE(MP_QSTR_matplotlib, lc_module_matplotlib);
