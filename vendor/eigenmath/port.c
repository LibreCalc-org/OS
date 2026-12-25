// SPDX-License-Identifier: GPL-3.0-only
// Runs Eigenmath without a C library or console. Memory, maths and number
// formatting come from Rust (math/eigenmath/src/lib.rs).
#include "port.h"

// From eigenmath.c.
struct atom;
extern struct atom **stack;
extern struct atom **symtab;
extern struct atom **binding;
extern struct atom **usrfunc;
extern char *strbuf;
extern jmp_buf jmpbuf;
extern int tos;
extern char *outbuf;
extern int outbuf_length;
void run(char *buf);
void gc(void);

// From Rust.
size_t port_format_g(double value, char *out, size_t size);
int port_interrupted(void);

// ---- string.h (memset, memcpy and strlen come from Rust's compiler_builtins) ----

int strcmp(const char *a, const char *b)
{
	while (*a && *a == *b)
		a++, b++;
	return (unsigned char) *a - (unsigned char) *b;
}

int strncmp(const char *a, const char *b, size_t n)
{
	for (; n; n--, a++, b++) {
		if (*a != *b)
			return (unsigned char) *a - (unsigned char) *b;
		if (*a == 0)
			break;
	}
	return 0;
}

char *strcpy(char *dest, const char *src)
{
	char *d = dest;
	while ((*d++ = *src++))
		;
	return dest;
}

char *strncpy(char *dest, const char *src, size_t n)
{
	size_t i = 0;
	for (; i < n && src[i]; i++)
		dest[i] = src[i];
	for (; i < n; i++)
		dest[i] = 0;
	return dest;
}

char *strchr(const char *s, int c)
{
	for (;; s++) {
		if (*s == (char) c)
			return (char *) s;
		if (*s == 0)
			return NULL;
	}
}

char *strdup(const char *s)
{
	size_t n = strlen(s) + 1;
	char *p = malloc(n);
	if (p == NULL)
		exit(1);
	return memcpy(p, s, n);
}

// ---- ctype.h (ASCII) ----

int isdigit(int c) { return c >= '0' && c <= '9'; }
int isupper(int c) { return c >= 'A' && c <= 'Z'; }
int islower(int c) { return c >= 'a' && c <= 'z'; }
int isalpha(int c) { return isupper(c) || islower(c); }
int isalnum(int c) { return isalpha(c) || isdigit(c); }
int isspace(int c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
int isxdigit(int c) { return isdigit(c) || ((c | 32) >= 'a' && (c | 32) <= 'f'); }
int toupper(int c) { return islower(c) ? c - 32 : c; }
int tolower(int c) { return isupper(c) ? c + 32 : c; }

// ---- stdlib.h ----

// Stored XOR 1, so that it starts at 1 but lives in .bss: the shared library can't have .data.
static uint32_t seed;

int rand(void)
{
	uint32_t next = (seed ^ 1) * 1103515245 + 12345;
	seed = next ^ 1;
	return (next >> 1) & RAND_MAX;
}

void srand(unsigned s)
{
	seed = s ^ 1;
}

// Insertion sort: Eigenmath sorts the terms of one expression, so n is small.
void qsort(void *base, size_t count, size_t size, int (*compare)(const void *, const void *))
{
	char *a = base;
	for (size_t i = 1; i < count; i++)
		for (size_t j = i; j > 0; j--) {
			char *x = a + (j - 1) * size, *y = a + j * size;
			if (compare(x, y) <= 0)
				break;
			for (size_t k = 0; k < size; k++) {
				char t = x[k];
				x[k] = y[k];
				y[k] = t;
			}
		}
}

time_t time(time_t *t)
{
	if (t)
		*t = 0;
	return 0;
}

// ---- stdio.h: just %d, %s, %c, %g and %% ----

struct sink {
	char *buffer;
	size_t size;
	size_t length;
};

static void put(struct sink *s, char c)
{
	if (s->length + 1 < s->size)
		s->buffer[s->length] = c;
	s->length++;
}

static void puts_(struct sink *s, const char *text)
{
	while (*text)
		put(s, *text++);
}

int vsnprintf(char *buffer, size_t size, const char *format, va_list args)
{
	struct sink s = { buffer, size, 0 };
	char digits[40];
	for (; *format; format++) {
		if (*format != '%') {
			put(&s, *format);
			continue;
		}
		switch (*++format) {
		case 'd': {
			int value = va_arg(args, int);
			unsigned magnitude = value < 0 ? -(unsigned) value : (unsigned) value;
			int n = 0;
			do
				digits[n++] = '0' + magnitude % 10;
			while (magnitude /= 10);
			if (value < 0)
				put(&s, '-');
			while (n)
				put(&s, digits[--n]);
			break;
		}
		case 's':
			puts_(&s, va_arg(args, const char *));
			break;
		case 'c':
			put(&s, (char) va_arg(args, int));
			break;
		case 'g':
			port_format_g(va_arg(args, double), digits, sizeof digits);
			puts_(&s, digits);
			break;
		case '%':
			put(&s, '%');
			break;
		default:
			return -1; // unsupported: format strings are all in eigenmath.c
		}
	}
	if (size)
		buffer[s.length < size ? s.length : size - 1] = 0;
	return s.length;
}

int snprintf(char *buffer, size_t size, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	int n = vsnprintf(buffer, size, format, args);
	va_end(args);
	return n;
}

// ---- setjmp.h (Thumb-2, hard float) ----

__attribute__((naked)) int setjmp(jmp_buf env)
{
	__asm__ volatile(
		"mov r2, sp\n"
		"stmia r0!, {r4-r11}\n"
		"stmia r0!, {r2, lr}\n"
		"vstmia r0, {d8-d15}\n"
		"movs r0, #0\n"
		"bx lr\n");
}

__attribute__((naked)) void longjmp(jmp_buf env, int value)
{
	__asm__ volatile(
		"ldmia r0!, {r4-r11}\n"
		"ldmia r0!, {r2, lr}\n"
		"vldmia r0, {d8-d15}\n"
		"mov sp, r2\n"
		"movs r0, r1\n"
		"it eq\n"
		"moveq r0, #1\n"
		"bx lr\n");
}

// ---- LibreCalc glue ----

enum { PORT_OK, PORT_ERROR, PORT_OUT_OF_MEMORY, PORT_TOO_LONG, PORT_INTERRUPTED };

static char *output;
static size_t output_size, output_length;
static int status;
static char *stack_limit, *stack_top;
static char *pending;

// Results are printed one per line, errors in RED (2) as "Stop: <message>".
void printbuf(char *s, int color)
{
	if (color == 2) {
		if (strncmp(s, "Stop: ", 6) != 0)
			return; // the echo of the failing input
		s += 6;
		status = PORT_ERROR;
		output_length = 0;
	}
	for (; *s; s++) {
		if (output_length + 1 == output_size) {
			if (status == PORT_OK)
				status = PORT_TOO_LONG;
			break;
		}
		output[output_length++] = *s;
	}
	output[output_length] = 0;
}

char *readfile(char *filename)
{
	(void) filename;
	return NULL;
}

// Eigenmath calls exit(1) when malloc fails, exit(0) for its exit command.
void exit(int code)
{
	if (code) {
		status = code == 1 ? PORT_OUT_OF_MEMORY : PORT_INTERRUPTED;
		output_length = 0;
		output[0] = 0;
	}
	longjmp(jmpbuf, 1);
}

static int work_done;

// Stops the evaluation when BACK or HOME is pressed. `work` keeps this rare enough to be cheap.
void port_poll(int work)
{
	work_done += work;
	if (work_done < 256)
		return;
	work_done = 0;
	if (port_interrupted())
		exit(2);
}

void port_untag_c_stack(void)
{
	jmp_buf registers;
	setjmp(registers);
	port_untag_stack((uintptr_t *) registers, (uintptr_t *) stack_top);
}

int port_stack_low(void)
{
	return (char *) __builtin_frame_address(0) < stack_limit;
}

int port_ready;

// All bignums, newest first, linked through the unused word that malloc (libc.rs) leaves in front
// of each block. Its lowest bit marks those gc() found in use.
static uintptr_t bignums;
int port_bignum_bytes;

static uintptr_t *next_bignum(uintptr_t bignum)
{
	return (uintptr_t *) bignum - 1;
}

void *port_bignum(size_t size)
{
	port_poll(1 + size / 64);
	void *p = malloc(size);
	if (p == NULL)
		exit(1);
	*next_bignum((uintptr_t) p) = bignums;
	bignums = (uintptr_t) p;
	port_bignum_bytes += size;
	return p;
}

void port_bignum_free(void *p)
{
	uintptr_t *link = &bignums;
	while (*link != (uintptr_t) p)
		link = next_bignum(*link);
	*link = *next_bignum(*link);
	free(p);
}

void port_bignum_keep(void *p)
{
	*next_bignum((uintptr_t) p) |= 1;
}

int port_bignum_sweep(void)
{
	int count = 0;
	uintptr_t *link = &bignums;
	while (*link) {
		uintptr_t p = *link, next = *next_bignum(p);
		if (next & 1) {
			*next_bignum(p) = next & ~(uintptr_t) 1;
			link = next_bignum(p);
			count++;
		} else {
			*link = next;
			free((void *) p);
		}
	}
	port_bignum_bytes = 0;
	return count;
}

struct port_buffer port_digits;

void port_buffer(struct port_buffer *buffer, int size)
{
	if (size <= buffer->size)
		return;
	free(buffer->data);
	buffer->size = 0;
	buffer->data = malloc(size);
	if (buffer->data == NULL)
		exit(1);
	buffer->size = size;
}

// The number of elements in `a` rows of `b`. More than this never fit in an app's memory.
int port_times(int a, int b)
{
	if ((long long) a * b > 100000)
		exit(1);
	return a * b;
}

static void run_pending(void)
{
	run(pending);
	// The app needs the memory to show the result.
	tos = 0;
	gc();
	if (outbuf_length > 4000) {
		free(outbuf);
		outbuf = NULL;
		outbuf_length = 0;
	}
	if (port_digits.size > 4000) {
		free(port_digits.data);
		port_digits.data = NULL;
		port_digits.size = 0;
	}
}

// Calls `function` with the stack pointer at `top`.
__attribute__((naked, noinline)) static void call_on_stack(void (*function)(void), char *top)
{
	__asm__ volatile(
		"push {r4, lr}\n"
		"mov r4, sp\n"
		"mov sp, r1\n"
		"blx r0\n"
		"mov sp, r4\n"
		"pop {r4, pc}\n");
}

static void *zeroed(size_t size)
{
	void *p = malloc(size);
	if (p == NULL)
		return NULL;
	return memset(p, 0, size);
}

// Evaluates `input` (several lines allowed) and writes the results, one per
// line, or the error to `out`. `stack` is the C stack for the evaluation, with `stack_size`
// bytes below `stack`'s 8-byte aligned top. Returns a PORT_* status.
int eigenmath_eval(char *input, char *out, size_t out_size, char *stack_base, size_t stack_size, size_t *out_length)
{
	if (out_size == 0)
		return PORT_ERROR;
	output = out;
	output_size = out_size;
	output_length = 0;
	out[0] = 0;
	status = PORT_OK;

	if (stack == NULL) {
		stack = zeroed(STACKSIZE * sizeof *stack);
		symtab = zeroed(27 * BUCKETSIZE * sizeof *symtab);
		binding = zeroed(27 * BUCKETSIZE * sizeof *binding);
		usrfunc = zeroed(27 * BUCKETSIZE * sizeof *usrfunc);
		strbuf = zeroed(STRBUFLEN);
		if (!stack || !symtab || !binding || !usrfunc || !strbuf) {
			free(stack), free(symtab), free(binding), free(usrfunc), free(strbuf);
			stack = NULL;
			return PORT_OUT_OF_MEMORY;
		}
	}

	stack_limit = stack_base + 6 * 1024; // room for whatever runs past eval's check
	char *top = (char *) ((uintptr_t) (stack_base + stack_size) & ~(uintptr_t) 7);
	stack_top = top;

	// One-line output instead of the 2D layout.
	pending = "tty = 1";
	call_on_stack(run_pending, top);
	output_length = 0;
	out[0] = 0;
	if (status != PORT_OK) {
		*out_length = 0;
		return status;
	}

	pending = input;
	call_on_stack(run_pending, top);

	// Strip the newline after each result.
	while (output_length && (out[output_length - 1] == '\n' || out[output_length - 1] == ' '))
		out[--output_length] = 0;
	*out_length = output_length;
	return status;
}
