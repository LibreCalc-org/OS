// SPDX-License-Identifier: GPL-3.0-only
// Same names and arguments as Epsilon's modules.
#include <math.h>
#include <string.h>
#include "py/obj.h"
#include "py/parsenum.h"
#include "py/runtime.h"
#include "lc_port.h"

static mp_obj_t time_sleep(mp_obj_t seconds_in) {
    mp_float_t seconds = mp_obj_get_float(seconds_in);
    if (isnan(seconds) || seconds < 0) {
        mp_raise_ValueError(MP_ERROR_TEXT("sleep length must be positive"));
    }
    seconds = seconds > 1e9 ? 1e9 : seconds; // 30 years, which fit in the microseconds
    uint64_t end = lc_python_uptime_us() + (uint64_t)(seconds * 1000000);
    for (uint64_t now; (now = lc_python_uptime_us()) < end;) {
        uint64_t left = end - now;
        lc_python_sleep_us(left < 20000 ? (uint32_t)left : 20000);
        lc_python_poll();
        mp_handle_pending(MP_HANDLE_PENDING_CALLBACKS_AND_EXCEPTIONS);
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(time_sleep_obj, time_sleep);

static mp_obj_t time_monotonic(void) {
    return mp_obj_new_float((mp_float_t)lc_python_uptime_us() / 1000000);
}
static MP_DEFINE_CONST_FUN_OBJ_0(time_monotonic_obj, time_monotonic);

static const mp_rom_map_elem_t time_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_time) },
    { MP_ROM_QSTR(MP_QSTR_sleep), MP_ROM_PTR(&time_sleep_obj) },
    { MP_ROM_QSTR(MP_QSTR_monotonic), MP_ROM_PTR(&time_monotonic_obj) },
};
static MP_DEFINE_CONST_DICT(time_globals, time_globals_table);

const mp_obj_module_t lc_module_time = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&time_globals,
};
MP_REGISTER_MODULE(MP_QSTR_time, lc_module_time);

#define KEY_BACK 5
static bool script_uses_back;

void lc_ion_reset_state(void) {
    script_uses_back = false;
}

// Reading the keys is slow: a loop that waits for one would take seconds to get to the VM's poll.
static mp_obj_t ion_keydown(mp_obj_t key_in) {
    mp_int_t key = mp_obj_get_int(key_in);
    script_uses_back |= key == KEY_BACK;
    uint64_t keys = lc_python_keys();
    if ((keys >> KEY_BACK & 1) && !script_uses_back) {
        lc_python_poll();
        mp_handle_pending(MP_HANDLE_PENDING_CALLBACKS_AND_EXCEPTIONS);
    }
    return mp_obj_new_bool(key >= 0 && key < 64 && (keys >> key & 1));
}
static MP_DEFINE_CONST_FUN_OBJ_1(ion_keydown_obj, ion_keydown);

static const mp_rom_map_elem_t ion_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_ion) },
    { MP_ROM_QSTR(MP_QSTR_keydown), MP_ROM_PTR(&ion_keydown_obj) },
    { MP_ROM_QSTR(MP_QSTR_KEY_LEFT), MP_ROM_INT(0) },
    { MP_ROM_QSTR(MP_QSTR_KEY_UP), MP_ROM_INT(1) },
    { MP_ROM_QSTR(MP_QSTR_KEY_DOWN), MP_ROM_INT(2) },
    { MP_ROM_QSTR(MP_QSTR_KEY_RIGHT), MP_ROM_INT(3) },
    { MP_ROM_QSTR(MP_QSTR_KEY_OK), MP_ROM_INT(4) },
    { MP_ROM_QSTR(MP_QSTR_KEY_BACK), MP_ROM_INT(5) },
    { MP_ROM_QSTR(MP_QSTR_KEY_HOME), MP_ROM_INT(6) },
    { MP_ROM_QSTR(MP_QSTR_KEY_ONOFF), MP_ROM_INT(8) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SHIFT), MP_ROM_INT(12) },
    { MP_ROM_QSTR(MP_QSTR_KEY_ALPHA), MP_ROM_INT(13) },
    { MP_ROM_QSTR(MP_QSTR_KEY_XNT), MP_ROM_INT(14) },
    { MP_ROM_QSTR(MP_QSTR_KEY_VAR), MP_ROM_INT(15) },
    { MP_ROM_QSTR(MP_QSTR_KEY_TOOLBOX), MP_ROM_INT(16) },
    { MP_ROM_QSTR(MP_QSTR_KEY_BACKSPACE), MP_ROM_INT(17) },
    { MP_ROM_QSTR(MP_QSTR_KEY_EXP), MP_ROM_INT(18) },
    { MP_ROM_QSTR(MP_QSTR_KEY_LN), MP_ROM_INT(19) },
    { MP_ROM_QSTR(MP_QSTR_KEY_LOG), MP_ROM_INT(20) },
    { MP_ROM_QSTR(MP_QSTR_KEY_IMAGINARY), MP_ROM_INT(21) },
    { MP_ROM_QSTR(MP_QSTR_KEY_COMMA), MP_ROM_INT(22) },
    { MP_ROM_QSTR(MP_QSTR_KEY_POWER), MP_ROM_INT(23) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SINE), MP_ROM_INT(24) },
    { MP_ROM_QSTR(MP_QSTR_KEY_COSINE), MP_ROM_INT(25) },
    { MP_ROM_QSTR(MP_QSTR_KEY_TANGENT), MP_ROM_INT(26) },
    { MP_ROM_QSTR(MP_QSTR_KEY_PI), MP_ROM_INT(27) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SQRT), MP_ROM_INT(28) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SQUARE), MP_ROM_INT(29) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SEVEN), MP_ROM_INT(30) },
    { MP_ROM_QSTR(MP_QSTR_KEY_EIGHT), MP_ROM_INT(31) },
    { MP_ROM_QSTR(MP_QSTR_KEY_NINE), MP_ROM_INT(32) },
    { MP_ROM_QSTR(MP_QSTR_KEY_LEFTPARENTHESIS), MP_ROM_INT(33) },
    { MP_ROM_QSTR(MP_QSTR_KEY_RIGHTPARENTHESIS), MP_ROM_INT(34) },
    { MP_ROM_QSTR(MP_QSTR_KEY_FOUR), MP_ROM_INT(36) },
    { MP_ROM_QSTR(MP_QSTR_KEY_FIVE), MP_ROM_INT(37) },
    { MP_ROM_QSTR(MP_QSTR_KEY_SIX), MP_ROM_INT(38) },
    { MP_ROM_QSTR(MP_QSTR_KEY_MULTIPLICATION), MP_ROM_INT(39) },
    { MP_ROM_QSTR(MP_QSTR_KEY_DIVISION), MP_ROM_INT(40) },
    { MP_ROM_QSTR(MP_QSTR_KEY_ONE), MP_ROM_INT(42) },
    { MP_ROM_QSTR(MP_QSTR_KEY_TWO), MP_ROM_INT(43) },
    { MP_ROM_QSTR(MP_QSTR_KEY_THREE), MP_ROM_INT(44) },
    { MP_ROM_QSTR(MP_QSTR_KEY_PLUS), MP_ROM_INT(45) },
    { MP_ROM_QSTR(MP_QSTR_KEY_MINUS), MP_ROM_INT(46) },
    { MP_ROM_QSTR(MP_QSTR_KEY_ZERO), MP_ROM_INT(48) },
    { MP_ROM_QSTR(MP_QSTR_KEY_DOT), MP_ROM_INT(49) },
    { MP_ROM_QSTR(MP_QSTR_KEY_EE), MP_ROM_INT(50) },
    { MP_ROM_QSTR(MP_QSTR_KEY_ANS), MP_ROM_INT(51) },
    { MP_ROM_QSTR(MP_QSTR_KEY_EXE), MP_ROM_INT(52) },
};
static MP_DEFINE_CONST_DICT(ion_globals, ion_globals_table);

const mp_obj_module_t lc_module_ion = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&ion_globals,
};
MP_REGISTER_MODULE(MP_QSTR_ion, lc_module_ion);

static const struct {
    const char *name;
    uint32_t rgb;
} color_names[] = {
    { "blue", 0x0000FF }, { "b", 0x0000FF }, { "red", 0xFF0000 }, { "r", 0xFF0000 },
    { "green", 0x50C102 }, { "g", 0x50C102 }, { "yellow", 0xFFFF00 }, { "y", 0xFFFF00 },
    { "brown", 0x8D7350 }, { "black", 0x000000 }, { "k", 0x000000 }, { "white", 0xFFFFFF },
    { "w", 0xFFFFFF }, { "pink", 0xFF99AA }, { "orange", 0xFE871F }, { "purple", 0x6E2D79 },
    { "gray", 0xA7A7A7 }, { "grey", 0xA7A7A7 }, { "cyan", 0x00FFFF }, { "magenta", 0xFF0588 },
    { "c", 0x00FFFF }, { "m", 0xFF0588 }, // matplotlib's, beyond Epsilon's names
};

static uint32_t component(mp_obj_t value, mp_float_t scale) {
    mp_float_t c = mp_obj_get_float(value) * scale;
    return c < 0 ? 0 : c > 255 ? 255 : (uint32_t)c;
}

static uint16_t rgb565(uint32_t rgb) {
    return (rgb >> 8 & 0xF800) | (rgb >> 5 & 0x07E0) | (rgb >> 3 & 0x001F);
}

// Accepts the same colors as Epsilon: (r, g, b) or [r, g, b] with float components, a name
// such as "red" or "r", "#RRGGBB", or a gray level string between "0.0" and "1.0".
uint16_t lc_color_from(mp_obj_t color, mp_float_t scale) {
    if (mp_obj_is_str(color)) {
        size_t length;
        const char *text = mp_obj_str_get_data(color, &length);
        for (size_t i = 0; i < MP_ARRAY_SIZE(color_names); i++) {
            if (strlen(color_names[i].name) == length && memcmp(color_names[i].name, text, length) == 0) {
                return rgb565(color_names[i].rgb);
            }
        }
        if (length > 0 && text[0] == '#') {
            if (length != 7) {
                mp_raise_ValueError(MP_ERROR_TEXT("RGB hex values are 6 bytes long"));
            }
            return rgb565(mp_obj_get_int(mp_parse_num_integer(text + 1, 6, 16, NULL)));
        }
        mp_float_t gray = mp_obj_get_float(mp_parse_num_float(text, length, false, NULL));
        if (gray >= 0 && gray <= 1) {
            uint32_t level = (uint32_t)(255 * gray);
            return rgb565(level << 16 | level << 8 | level);
        }
        mp_raise_ValueError(MP_ERROR_TEXT("Gray levels are between 0.0 and 1.0"));
    }
    if (mp_obj_is_int(color)) {
        mp_raise_TypeError(MP_ERROR_TEXT("Int are not colors"));
    }
    size_t count;
    mp_obj_t *items;
    mp_obj_get_array(color, &count, &items);
    if (count != 3) {
        mp_raise_TypeError(MP_ERROR_TEXT("Color needs 3 components"));
    }
    return rgb565(component(items[0], scale) << 16 | component(items[1], scale) << 8 | component(items[2], scale));
}

// Components come back as the screen stores them, in RGB565.
mp_obj_t lc_rgb_tuple(uint16_t pixel) {
    uint32_t r = pixel >> 11 & 0x1F, g = pixel >> 5 & 0x3F, b = pixel & 0x1F;
    mp_obj_t items[3] = {
        MP_OBJ_NEW_SMALL_INT(r << 3 | r >> 2),
        MP_OBJ_NEW_SMALL_INT(g << 2 | g >> 4),
        MP_OBJ_NEW_SMALL_INT(b << 3 | b >> 2),
    };
    return mp_obj_new_tuple(3, items);
}

static mp_obj_t kd_color(size_t n_args, const mp_obj_t *args) {
    if (n_args == 3) {
        mp_obj_t components = mp_obj_new_tuple(3, args);
        return lc_rgb_tuple(lc_color_from(components, 1));
    }
    if (n_args == 1) {
        return lc_rgb_tuple(lc_color_from(args[0], 1));
    }
    mp_raise_TypeError(MP_ERROR_TEXT("color takes 1 or 3 arguments"));
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(kd_color_obj, 1, 3, kd_color);

static mp_obj_t kd_fill_rect(size_t n_args, const mp_obj_t *args) {
    (void)n_args;
    mp_int_t x = mp_obj_get_int(args[0]), y = mp_obj_get_int(args[1]);
    mp_int_t width = mp_obj_get_int(args[2]), height = mp_obj_get_int(args[3]);
    if (width < 0) {
        x += width;
        width = -width;
    }
    if (height < 0) {
        y += height;
        height = -height;
    }
    lc_kd_fill_rect(x, y, width, height, lc_color_from(args[4], 1));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(kd_fill_rect_obj, 5, 5, kd_fill_rect);

static mp_obj_t kd_set_pixel(mp_obj_t x, mp_obj_t y, mp_obj_t color) {
    lc_kd_fill_rect(mp_obj_get_int(x), mp_obj_get_int(y), 1, 1, lc_color_from(color, 1));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_3(kd_set_pixel_obj, kd_set_pixel);

static mp_obj_t kd_get_pixel(mp_obj_t x, mp_obj_t y) {
    return lc_rgb_tuple(lc_kd_get_pixel(mp_obj_get_int(x), mp_obj_get_int(y)));
}
static MP_DEFINE_CONST_FUN_OBJ_2(kd_get_pixel_obj, kd_get_pixel);

static mp_obj_t kd_draw_string(size_t n_args, const mp_obj_t *args) {
    size_t length;
    const char *text = mp_obj_str_get_data(args[0], &length);
    uint16_t color = n_args > 3 ? lc_color_from(args[3], 1) : 0x0000;
    uint16_t background = n_args > 4 ? lc_color_from(args[4], 1) : 0xFFFF;
    lc_kd_draw_string(text, length, mp_obj_get_int(args[1]), mp_obj_get_int(args[2]), color, background);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(kd_draw_string_obj, 3, 5, kd_draw_string);

static const mp_rom_map_elem_t kandinsky_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_kandinsky) },
    { MP_ROM_QSTR(MP_QSTR_color), MP_ROM_PTR(&kd_color_obj) },
    { MP_ROM_QSTR(MP_QSTR_fill_rect), MP_ROM_PTR(&kd_fill_rect_obj) },
    { MP_ROM_QSTR(MP_QSTR_set_pixel), MP_ROM_PTR(&kd_set_pixel_obj) },
    { MP_ROM_QSTR(MP_QSTR_get_pixel), MP_ROM_PTR(&kd_get_pixel_obj) },
    { MP_ROM_QSTR(MP_QSTR_draw_string), MP_ROM_PTR(&kd_draw_string_obj) },
};
static MP_DEFINE_CONST_DICT(kandinsky_globals, kandinsky_globals_table);

const mp_obj_module_t lc_module_kandinsky = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&kandinsky_globals,
};
MP_REGISTER_MODULE(MP_QSTR_kandinsky, lc_module_kandinsky);

extern const mp_obj_module_t ulab_numpy_module;
MP_REGISTER_MODULE(MP_QSTR_numpy, ulab_numpy_module);
