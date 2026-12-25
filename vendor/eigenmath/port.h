// SPDX-License-Identifier: GPL-3.0-only
// The C library subset Eigenmath uses. LibreCalc has no libc: port.c and the
// librecalc-eigenmath crate implement these.
#ifndef EIGENMATH_PORT_H
#define EIGENMATH_PORT_H

// Sizes for a calculator app (about 290 KiB of RAM in all), instead of a desktop's.
#define STACKSIZE 4000 // evaluation stack, in atoms (16 KiB)
#define BLOCKSIZE 1024 // atoms are allocated 1024 at a time (16 KiB)...
#define MAXBLOCKS 8    // ...up to 128 KiB
#define BUCKETSIZE 50  // symbols per initial letter: 3 tables of 27 * 50 pointers
#define STRBUFLEN 1000

#include <stddef.h>
#include <stdint.h>
#include <stdarg.h>

// stdlib.h
#define RAND_MAX 0x7fffffff
void *malloc(size_t size);
void *realloc(void *pointer, size_t size);
void free(void *pointer);
void exit(int status) __attribute__((noreturn));
int rand(void);
void srand(unsigned seed);
double atof(const char *s);
#define abs(x) __builtin_abs(x)
void qsort(void *base, size_t count, size_t size, int (*compare)(const void *, const void *));

// string.h
void *memset(void *dest, int c, size_t n);
void *memcpy(void *dest, const void *src, size_t n);
size_t strlen(const char *s);
int strcmp(const char *a, const char *b);
int strncmp(const char *a, const char *b, size_t n);
char *strcpy(char *dest, const char *src);
char *strncpy(char *dest, const char *src, size_t n);
char *strchr(const char *s, int c);
char *strdup(const char *s);

// ctype.h
int isdigit(int c);
int isalpha(int c);
int isalnum(int c);
int isspace(int c);
int isupper(int c);
int islower(int c);
int isxdigit(int c);
int toupper(int c);
int tolower(int c);

// stdio.h
int snprintf(char *buffer, size_t size, const char *format, ...);
int vsnprintf(char *buffer, size_t size, const char *format, va_list args);

// time.h
typedef long time_t;
time_t time(time_t *t);

// setjmp.h: r4-r11, sp, lr and d8-d15.
typedef unsigned long long jmp_buf[13];
int setjmp(jmp_buf env) __attribute__((returns_twice));
void longjmp(jmp_buf env, int value) __attribute__((noreturn));

// math.h
#define HUGE_VAL __builtin_huge_val()
#define INFINITY __builtin_inf()
#define NAN __builtin_nan("")
#define M_PI 3.14159265358979323846
#define M_E 2.7182818284590452354
#define isnan(x) __builtin_isnan(x)
#define isinf(x) __builtin_isinf(x)
#define isfinite(x) __builtin_isfinite(x)
#define fabs(x) __builtin_fabs(x)
#define floor(x) __builtin_floor(x)
#define ceil(x) __builtin_ceil(x)
#define trunc(x) __builtin_trunc(x)
#define round(x) __builtin_round(x)
double sqrt(double x);
double fmod(double x, double y);
double pow(double x, double y);
double exp(double x);
double log(double x);
double log10(double x);
double sin(double x);
double cos(double x);
double tan(double x);
double asin(double x);
double acos(double x);
double atan(double x);
double atan2(double y, double x);
double sinh(double x);
double cosh(double x);
double tanh(double x);
double asinh(double x);
double acosh(double x);
double atanh(double x);
double erf(double x);
double erfc(double x);
double tgamma(double x);
double lgamma(double x);
double hypot(double x, double y);
double scalbn(double x, int n);
double modf(double x, double *integer);
double frexp(double x, int *exponent);
double ldexp(double x, int exponent);

// LibreCalc glue (port.c).
void printbuf(char *s, int color);
char *readfile(char *filename);
int port_stack_low(void);
extern int port_ready;
extern int port_bignum_bytes;
void *port_bignum(size_t size);
void port_bignum_free(void *p);
void port_bignum_keep(void *p);
int port_bignum_sweep(void);
struct port_buffer {
	char *data;
	int size;
};
extern struct port_buffer port_digits;
void port_buffer(struct port_buffer *buffer, int size);
int port_times(int a, int b);
void port_poll(int work);
void port_untag_c_stack(void);
void port_roots(double *re, double *im, int n);

// port_atoms.h.
struct atom;
double port_ratio(uint32_t *a, uint32_t *b);
double port_tan(double x);
int port_sign(struct atom *p);
int port_complex_power(struct atom *p, struct atom *c);
int port_polar(struct atom *p, struct atom *c);
void port_unit(struct atom *EXPO);
void port_arctan_tan(struct atom *x);
void port_principal(void);
void port_matrix_product(int h);
void port_matrix_power(void);
void port_save_symbol(struct atom *p);
void port_restore_symbol(void);
void port_restore_symbols(void);
void port_untag_stack(uintptr_t *from, uintptr_t *to);

#endif
