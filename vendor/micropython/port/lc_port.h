// SPDX-License-Identifier: GPL-3.0-only
#ifndef LC_PORT_H
#define LC_PORT_H

#include "py/obj.h"

uint64_t lc_python_uptime_us(void);
void lc_python_sleep_us(uint32_t microseconds);
void lc_python_poll(void);
uint64_t lc_python_keys(void);

// kandinsky: canvas coordinates, from the top left of the 320 × 222 area.
void lc_kd_fill_rect(int x, int y, int width, int height, uint16_t color);
uint16_t lc_kd_get_pixel(int x, int y);
void lc_kd_draw_string(const char *text, size_t length, int x, int y, uint16_t color, uint16_t background);

// turtle: turtle coordinates, from the center with y up.
void lc_turtle_line(double x0, double y0, double x1, double y1, int width, uint16_t color);
void lc_turtle_show(double x, double y, double heading);
void lc_turtle_hide(void);
void lc_turtle_clear(void);
void lc_turtle_write(const char *text, size_t length, double x, double y, uint16_t color);

enum { LC_PLOT_SEGMENT, LC_PLOT_ARROW, LC_PLOT_DOT, LC_PLOT_RECT, LC_PLOT_LABEL };
typedef struct _lc_plot_item {
    float a, b, c, d; // segment or arrow (a, b) to (c, d); dot or label (a, b); rect left, right, top, bottom
    mp_obj_t text;    // label
    float e;          // arrow head width, 0 for the default
    uint16_t color;
    uint8_t kind;
} lc_plot_item;
typedef struct {
    const lc_plot_item *items;
    size_t count;
    float xmin, xmax, ymin, ymax;
    uint8_t axes, grid;
} lc_plot;
void lc_plot_show(const lc_plot *plot);

// Tuple components are multiplied by scale.
uint16_t lc_color_from(mp_obj_t color, mp_float_t scale);
mp_obj_t lc_rgb_tuple(uint16_t pixel);

void lc_ion_reset_state(void);
void lc_turtle_reset_state(void);
void lc_pyplot_reset_state(void);

#endif
