// SPDX-License-Identifier: GPL-3.0-only
// turtle, with the functions and defaults of Epsilon's. The pixels are drawn in Rust
// (apps/python/src/turtle.rs); this keeps the state and animates the moves.
#include <math.h>
#include "py/runtime.h"
#include "lc_port.h"

#define DEFAULT_SPEED 8
#define MAX_SPEED 10
#define FRAME_US 16000
#define MAX_POSITION 30000.0 // keeps coordinates inside what the screen code handles
#define PI 3.14159265358979323846

static struct {
    mp_float_t x, y, heading; // heading in degrees, counterclockwise from east
    uint16_t color;
    uint8_t speed, pen_size, color_mode;
    bool pen_down, visible;
} turtle;

void lc_turtle_reset_state(void) {
    turtle.x = turtle.y = turtle.heading = 0;
    turtle.color = 0x0000;
    turtle.speed = DEFAULT_SPEED;
    turtle.pen_size = 1;
    turtle.color_mode = 255;
    turtle.pen_down = turtle.visible = true;
}

static void show(void) {
    if (turtle.visible) {
        lc_turtle_show(turtle.x, turtle.y, turtle.heading);
    }
}

static mp_float_t number(mp_obj_t value) {
    mp_float_t number = mp_obj_get_float(value);
    if (!isfinite(number)) {
        mp_raise_ValueError(MP_ERROR_TEXT("must be a finite number"));
    }
    return number;
}

static mp_float_t part_inside(mp_float_t start, mp_float_t step) {
    mp_float_t room = step < 0 ? MAX_POSITION + start : MAX_POSITION - start;
    mp_float_t length = MICROPY_FLOAT_C_FUN(fabs)(step);
    return length > room ? room / length : 1;
}

// Animated at `speed` pixels a frame while the turtle is visible; at once otherwise.
static void move_to(mp_float_t x, mp_float_t y) {
    mp_float_t dx = x - turtle.x, dy = y - turtle.y;
    mp_float_t part_x = part_inside(turtle.x, dx), part_y = part_inside(turtle.y, dy);
    mp_float_t part = part_x < part_y ? part_x : part_y;
    dx *= part;
    dy *= part;
    mp_float_t length = MICROPY_FLOAT_C_FUN(sqrt)(dx * dx + dy * dy);
    int frames = 1;
    if (turtle.visible && turtle.speed > 0) {
        frames = (int)MICROPY_FLOAT_C_FUN(ceil)(length / turtle.speed);
        frames = frames < 1 ? 1 : frames;
    }
    mp_float_t start_x = turtle.x, start_y = turtle.y;
    for (int frame = 1; frame <= frames; frame++) {
        mp_float_t next_x = start_x + dx * frame / frames, next_y = start_y + dy * frame / frames;
        lc_turtle_hide();
        if (turtle.pen_down) {
            lc_turtle_line(turtle.x, turtle.y, next_x, next_y, turtle.pen_size, turtle.color);
        }
        turtle.x = next_x;
        turtle.y = next_y;
        show();
        if (frames > 1) {
            lc_python_sleep_us(FRAME_US);
        }
        lc_python_poll();
        mp_handle_pending(MP_HANDLE_PENDING_CALLBACKS_AND_EXCEPTIONS);
    }
}

static void turn_to(mp_float_t heading) {
    heading = MICROPY_FLOAT_C_FUN(fmod)(heading, 360);
    turtle.heading = heading < 0 ? heading + 360 : heading;
    show();
}

static void point_from(size_t n_args, const mp_obj_t *args, mp_float_t *x, mp_float_t *y) {
    if (n_args == 1) {
        mp_obj_t *items;
        mp_obj_get_array_fixed_n(args[0], 2, &items);
        *x = number(items[0]);
        *y = number(items[1]);
    } else {
        *x = number(args[0]);
        *y = number(args[1]);
    }
}

static void forward(mp_float_t distance) {
    mp_float_t angle = turtle.heading * (PI / 180);
    move_to(turtle.x + distance * MICROPY_FLOAT_C_FUN(cos)(angle),
        turtle.y + distance * MICROPY_FLOAT_C_FUN(sin)(angle));
}

static mp_obj_t turtle_forward(mp_obj_t distance) {
    forward(number(distance));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_forward_obj, turtle_forward);

static mp_obj_t turtle_backward(mp_obj_t distance) {
    forward(-number(distance));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_backward_obj, turtle_backward);

static mp_obj_t turtle_left(mp_obj_t angle) {
    turn_to(turtle.heading + number(angle));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_left_obj, turtle_left);

static mp_obj_t turtle_right(mp_obj_t angle) {
    turn_to(turtle.heading - number(angle));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_right_obj, turtle_right);

static mp_obj_t turtle_goto(size_t n_args, const mp_obj_t *args) {
    mp_float_t x, y;
    point_from(n_args, args, &x, &y);
    move_to(x, y);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_goto_obj, 1, 2, turtle_goto);

static mp_obj_t turtle_setheading(mp_obj_t heading) {
    turn_to(number(heading));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_setheading_obj, turtle_setheading);

// The same polygon as CPython's turtle: the center is `radius` to the left.
static mp_obj_t turtle_circle(size_t n_args, const mp_obj_t *args) {
    mp_float_t radius = number(args[0]);
    mp_float_t extent = n_args > 1 ? number(args[1]) : 360;
    mp_float_t fraction = MICROPY_FLOAT_C_FUN(fabs)(extent) / 360;
    mp_float_t sides = MICROPY_FLOAT_C_FUN(fabs)(radius) / 6 + 11;
    mp_float_t count = (sides < 59 ? sides : 59) * fraction;
    int steps = 1 + (int)(count < 1e6 ? count : 1e6);
    mp_float_t step_angle = extent / steps;
    mp_float_t step_length = 2 * radius * MICROPY_FLOAT_C_FUN(sin)(step_angle * (PI / 360));
    if (radius < 0) {
        step_length = -step_length;
        step_angle = -step_angle;
    }
    turn_to(turtle.heading + step_angle / 2);
    for (int i = 0; i < steps; i++) {
        forward(step_length);
        turn_to(turtle.heading + (i + 1 < steps ? step_angle : 0));
    }
    turn_to(turtle.heading + step_angle / 2);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_circle_obj, 1, 2, turtle_circle);

static mp_obj_t turtle_speed(size_t n_args, const mp_obj_t *args) {
    if (n_args == 0) {
        return MP_OBJ_NEW_SMALL_INT(turtle.speed);
    }
    mp_int_t speed = mp_obj_get_int(args[0]);
    turtle.speed = speed < 0 ? 0 : speed > MAX_SPEED ? MAX_SPEED : speed;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_speed_obj, 0, 1, turtle_speed);

static mp_obj_t turtle_position(void) {
    mp_obj_t items[2] = { mp_obj_new_float(turtle.x), mp_obj_new_float(turtle.y) };
    return mp_obj_new_tuple(2, items);
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_position_obj, turtle_position);

static mp_obj_t turtle_heading(void) {
    return mp_obj_new_float(turtle.heading);
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_heading_obj, turtle_heading);

static mp_obj_t turtle_distance(size_t n_args, const mp_obj_t *args) {
    mp_float_t x, y;
    point_from(n_args, args, &x, &y);
    return mp_obj_new_float(MICROPY_FLOAT_C_FUN(sqrt)((x - turtle.x) * (x - turtle.x) + (y - turtle.y) * (y - turtle.y)));
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_distance_obj, 1, 2, turtle_distance);

static mp_obj_t turtle_pendown(void) {
    turtle.pen_down = true;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_pendown_obj, turtle_pendown);

static mp_obj_t turtle_penup(void) {
    turtle.pen_down = false;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_penup_obj, turtle_penup);

static mp_obj_t turtle_isdown(void) {
    return mp_obj_new_bool(turtle.pen_down);
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_isdown_obj, turtle_isdown);

static mp_obj_t turtle_pensize(size_t n_args, const mp_obj_t *args) {
    if (n_args == 0) {
        return MP_OBJ_NEW_SMALL_INT(turtle.pen_size);
    }
    mp_int_t size = mp_obj_get_int(args[0]);
    turtle.pen_size = size < 1 ? 1 : size > 30 ? 30 : size;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_pensize_obj, 0, 1, turtle_pensize);

static mp_obj_t turtle_isvisible(void) {
    return mp_obj_new_bool(turtle.visible);
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_isvisible_obj, turtle_isvisible);

static mp_obj_t turtle_showturtle(void) {
    turtle.visible = true;
    show();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_showturtle_obj, turtle_showturtle);

static mp_obj_t turtle_hideturtle(void) {
    turtle.visible = false;
    lc_turtle_hide();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_hideturtle_obj, turtle_hideturtle);

static mp_obj_t turtle_color(size_t n_args, const mp_obj_t *args) {
    if (n_args == 0) {
        mp_obj_t components = lc_rgb_tuple(turtle.color);
        if (turtle.color_mode == 255) {
            return components;
        }
        mp_obj_t *items, scaled[3];
        mp_obj_get_array_fixed_n(components, 3, &items);
        for (int i = 0; i < 3; i++) {
            scaled[i] = mp_obj_new_float((mp_float_t)MP_OBJ_SMALL_INT_VALUE(items[i]) / 255);
        }
        return mp_obj_new_tuple(3, scaled);
    }
    if (n_args == 2) {
        mp_raise_TypeError(MP_ERROR_TEXT("color takes 1 or 3 arguments"));
    }
    mp_obj_t color = n_args == 3 ? mp_obj_new_tuple(3, args) : args[0];
    turtle.color = lc_color_from(color, turtle.color_mode == 255 ? 1 : 255);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_color_obj, 0, 3, turtle_color);

static mp_obj_t turtle_colormode(size_t n_args, const mp_obj_t *args) {
    if (n_args == 0) {
        return turtle.color_mode == 255 ? MP_OBJ_NEW_SMALL_INT(255) : mp_obj_new_float(1.0);
    }
    mp_float_t mode = mp_obj_get_float(args[0]);
    if (mode != 1 && mode != 255) {
        mp_raise_ValueError(MP_ERROR_TEXT("Colormode can be 1 or 255"));
    }
    turtle.color_mode = (uint8_t)mode;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(turtle_colormode_obj, 0, 1, turtle_colormode);

static mp_obj_t turtle_reset(void) {
    lc_turtle_hide();
    lc_turtle_clear();
    lc_turtle_reset_state();
    show();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_0(turtle_reset_obj, turtle_reset);

static mp_obj_t turtle_write(mp_obj_t text_in) {
    if (!mp_obj_is_str(text_in)) {
        text_in = mp_call_function_1(MP_OBJ_FROM_PTR(&mp_type_str), text_in);
    }
    size_t length;
    const char *text = mp_obj_str_get_data(text_in, &length);
    lc_turtle_hide();
    lc_turtle_write(text, length, turtle.x, turtle.y, turtle.color);
    show();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(turtle_write_obj, turtle_write);

static const mp_rom_map_elem_t turtle_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_turtle) },
    { MP_ROM_QSTR(MP_QSTR_forward), MP_ROM_PTR(&turtle_forward_obj) },
    { MP_ROM_QSTR(MP_QSTR_fd), MP_ROM_PTR(&turtle_forward_obj) },
    { MP_ROM_QSTR(MP_QSTR_backward), MP_ROM_PTR(&turtle_backward_obj) },
    { MP_ROM_QSTR(MP_QSTR_bk), MP_ROM_PTR(&turtle_backward_obj) },
    { MP_ROM_QSTR(MP_QSTR_back), MP_ROM_PTR(&turtle_backward_obj) },
    { MP_ROM_QSTR(MP_QSTR_right), MP_ROM_PTR(&turtle_right_obj) },
    { MP_ROM_QSTR(MP_QSTR_rt), MP_ROM_PTR(&turtle_right_obj) },
    { MP_ROM_QSTR(MP_QSTR_left), MP_ROM_PTR(&turtle_left_obj) },
    { MP_ROM_QSTR(MP_QSTR_lt), MP_ROM_PTR(&turtle_left_obj) },
    { MP_ROM_QSTR(MP_QSTR_goto), MP_ROM_PTR(&turtle_goto_obj) },
    { MP_ROM_QSTR(MP_QSTR_setpos), MP_ROM_PTR(&turtle_goto_obj) },
    { MP_ROM_QSTR(MP_QSTR_setposition), MP_ROM_PTR(&turtle_goto_obj) },
    { MP_ROM_QSTR(MP_QSTR_setheading), MP_ROM_PTR(&turtle_setheading_obj) },
    { MP_ROM_QSTR(MP_QSTR_seth), MP_ROM_PTR(&turtle_setheading_obj) },
    { MP_ROM_QSTR(MP_QSTR_circle), MP_ROM_PTR(&turtle_circle_obj) },
    { MP_ROM_QSTR(MP_QSTR_speed), MP_ROM_PTR(&turtle_speed_obj) },
    { MP_ROM_QSTR(MP_QSTR_position), MP_ROM_PTR(&turtle_position_obj) },
    { MP_ROM_QSTR(MP_QSTR_pos), MP_ROM_PTR(&turtle_position_obj) },
    { MP_ROM_QSTR(MP_QSTR_heading), MP_ROM_PTR(&turtle_heading_obj) },
    { MP_ROM_QSTR(MP_QSTR_distance), MP_ROM_PTR(&turtle_distance_obj) },
    { MP_ROM_QSTR(MP_QSTR_pendown), MP_ROM_PTR(&turtle_pendown_obj) },
    { MP_ROM_QSTR(MP_QSTR_pd), MP_ROM_PTR(&turtle_pendown_obj) },
    { MP_ROM_QSTR(MP_QSTR_down), MP_ROM_PTR(&turtle_pendown_obj) },
    { MP_ROM_QSTR(MP_QSTR_penup), MP_ROM_PTR(&turtle_penup_obj) },
    { MP_ROM_QSTR(MP_QSTR_pu), MP_ROM_PTR(&turtle_penup_obj) },
    { MP_ROM_QSTR(MP_QSTR_up), MP_ROM_PTR(&turtle_penup_obj) },
    { MP_ROM_QSTR(MP_QSTR_isdown), MP_ROM_PTR(&turtle_isdown_obj) },
    { MP_ROM_QSTR(MP_QSTR_pensize), MP_ROM_PTR(&turtle_pensize_obj) },
    { MP_ROM_QSTR(MP_QSTR_width), MP_ROM_PTR(&turtle_pensize_obj) },
    { MP_ROM_QSTR(MP_QSTR_isvisible), MP_ROM_PTR(&turtle_isvisible_obj) },
    { MP_ROM_QSTR(MP_QSTR_showturtle), MP_ROM_PTR(&turtle_showturtle_obj) },
    { MP_ROM_QSTR(MP_QSTR_st), MP_ROM_PTR(&turtle_showturtle_obj) },
    { MP_ROM_QSTR(MP_QSTR_hideturtle), MP_ROM_PTR(&turtle_hideturtle_obj) },
    { MP_ROM_QSTR(MP_QSTR_ht), MP_ROM_PTR(&turtle_hideturtle_obj) },
    { MP_ROM_QSTR(MP_QSTR_color), MP_ROM_PTR(&turtle_color_obj) },
    { MP_ROM_QSTR(MP_QSTR_pencolor), MP_ROM_PTR(&turtle_color_obj) },
    { MP_ROM_QSTR(MP_QSTR_colormode), MP_ROM_PTR(&turtle_colormode_obj) },
    { MP_ROM_QSTR(MP_QSTR_reset), MP_ROM_PTR(&turtle_reset_obj) },
    { MP_ROM_QSTR(MP_QSTR_write), MP_ROM_PTR(&turtle_write_obj) },
};
static MP_DEFINE_CONST_DICT(turtle_globals, turtle_globals_table);

const mp_obj_module_t lc_module_turtle = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&turtle_globals,
};
MP_REGISTER_MODULE(MP_QSTR_turtle, lc_module_turtle);
