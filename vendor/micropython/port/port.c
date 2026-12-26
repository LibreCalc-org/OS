// SPDX-License-Identifier: GPL-3.0-only
#include <string.h>
#include "genhdr/mpversion.h"
#include "py/builtin.h"
#include "py/compile.h"
#include "py/gc.h"
#include "py/mperrno.h"
#include "py/mphal.h"
#include "py/repl.h"
#include "py/runtime.h"
#include "py/stackctrl.h"
#include "shared/runtime/gchelper.h"
#include "lc_port.h"

// From Rust.
void lc_python_write(const char *text, size_t length, int kind);
int lc_python_back_pressed(void);
void lc_python_fatal(void) __attribute__((noreturn));
size_t lc_python_script_size(const char *name, size_t length); // SIZE_MAX if there is none
void lc_python_script_read(const char *name, size_t length, char *buffer, size_t size);
int lc_python_input(const char **text, size_t *length);

enum { LC_OK, LC_ERROR, LC_INTERRUPTED, LC_EXIT };
// What lc_python_write prints, for the console to color it.
enum { LC_OUTPUT, LC_TRACEBACK, LC_NOTE };

// memcpy, memmove, memset, memcmp and strlen come from compiler_builtins.

int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++, b++;
    }
    return (unsigned char)*a - (unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) {
        if (*a != *b) {
            return (unsigned char)*a - (unsigned char)*b;
        }
        if (*a == 0) {
            break;
        }
    }
    return 0;
}

char *strchr(const char *s, int c) {
    for (;; s++) {
        if (*s == (char)c) {
            return (char *)s;
        }
        if (*s == 0) {
            return NULL;
        }
    }
}

void mp_hal_stdout_tx_strn_cooked(const char *text, size_t length) {
    lc_python_write(text, length, LC_OUTPUT);
}

void mp_hal_stdout_tx_str(const char *text) {
    lc_python_write(text, strlen(text), LC_OUTPUT);
}

static void print_traceback(void *env, const char *text, size_t length) {
    (void)env;
    lc_python_write(text, length, LC_TRACEBACK);
}

mp_import_stat_t mp_import_stat(const char *path) {
    return lc_python_script_size(path, strlen(path)) == SIZE_MAX ? MP_IMPORT_STAT_NO_EXIST : MP_IMPORT_STAT_FILE;
}

mp_lexer_t *mp_lexer_new_from_file(qstr filename) {
    size_t length;
    const char *name = (const char *)qstr_data(filename, &length);
    size_t size = lc_python_script_size(name, length);
    if (size == SIZE_MAX) {
        mp_raise_OSError(MP_ENOENT);
    }
    char *source = m_new(char, size + 1);
    lc_python_script_read(name, length, source, size);
    return mp_lexer_new_from_str_len(filename, source, size, size + 1);
}

int lc_python_readline(struct _vstr_t *line, const char *prompt) {
    mp_hal_stdout_tx_str(prompt);
    const char *text;
    size_t length;
    int status = lc_python_input(&text, &length);
    if (status == 0) {
        vstr_add_strn(line, text, length);
    }
    return status;
}

uint32_t lc_python_random_seed(void) {
    return (uint32_t)lc_python_uptime_us();
}

void gc_collect(void) {
    gc_collect_start();
    gc_helper_collect_regs_and_stack();
    gc_collect_end();
}

void nlr_jump_fail(void *value) {
    (void)value;
    lc_python_fatal();
}

void lc_python_poll(void) {
    if (lc_python_back_pressed()) {
        mp_sched_keyboard_interrupt();
    }
}

// Each entry point runs on the interpreter's own stack.

static struct {
    const char *source;
    size_t length;
    const char *name;
    size_t name_length;
    int repl;
    int status;
} job;

__attribute__((naked, noinline)) static void call_on_stack(void (*function)(void), char *top) {
    __asm__ volatile (
        "push {r4, lr}\n"
        "mov r4, sp\n"
        "mov sp, r1\n"
        "blx r0\n"
        "mov sp, r4\n"
        "pop {r4, pc}\n");
}

static char *stack_top;
static char *heap_start, *heap_end;

static void print_exception(mp_obj_t exception) {
    const mp_print_t print = { NULL, print_traceback };
    nlr_buf_t nlr;
    if (nlr_push(&nlr) == 0) {
        mp_obj_print_exception(&print, exception);
        nlr_pop();
    } else {
        mp_printf(&print, "\n%q\n", mp_obj_get_type(exception)->name);
    }
}

static void execute(void) {
    if (!job.repl) { // a script starts anew, the REPL goes on after it
        mp_deinit();
        gc_init(heap_start, heap_end);
        mp_init();
        lc_ion_reset_state();
        lc_turtle_reset_state();
        lc_pyplot_reset_state();
    }
    MP_STATE_THREAD(mp_pending_exception) = MP_OBJ_NULL; // BACK came too late for the last one
    nlr_buf_t nlr;
    if (nlr_push(&nlr) == 0) {
        qstr file = job.name_length ? qstr_from_strn(job.name, job.name_length) : MP_QSTR__lt_stdin_gt_;
        mp_lexer_t *lexer = mp_lexer_new_from_str_len(file, job.source, job.length, 0);
        qstr name = lexer->source_name;
        mp_parse_tree_t tree = mp_parse(lexer, job.repl ? MP_PARSE_SINGLE_INPUT : MP_PARSE_FILE_INPUT);
        mp_obj_t module = mp_compile(&tree, name, job.repl);
        mp_call_function_0(module);
        nlr_pop();
        job.status = LC_OK;
        return;
    }
    mp_obj_t exception = MP_OBJ_FROM_PTR(nlr.ret_val);
    const mp_obj_type_t *type = mp_obj_get_type(exception);
    if (mp_obj_is_subclass_fast(MP_OBJ_FROM_PTR(type), MP_OBJ_FROM_PTR(&mp_type_SystemExit))) {
        job.status = LC_EXIT;
        return;
    }
    print_exception(exception);
    job.status = mp_obj_is_subclass_fast(MP_OBJ_FROM_PTR(type), MP_OBJ_FROM_PTR(&mp_type_KeyboardInterrupt))
        ? LC_INTERRUPTED : LC_ERROR;
}

static void start(void) {
    mp_init();
    lc_turtle_reset_state();
    lc_pyplot_reset_state();
    static const char banner[] = "MicroPython " MICROPY_VERSION_STRING "\n";
    lc_python_write(banner, sizeof banner - 1, LC_NOTE);
}

void lc_python_init(void *heap, size_t heap_size, char *stack, size_t stack_size) {
    stack_top = (char *)((uintptr_t)(stack + stack_size) & ~(uintptr_t)7);
    mp_stack_set_top(stack_top);
    // Leaves room for the C code that runs past the last check.
    mp_stack_set_limit(stack_size - 4 * 1024);
    heap_start = heap;
    heap_end = heap_start + heap_size;
    gc_init(heap_start, heap_end);
    call_on_stack(start, stack_top);
}

// Runs `source`, from the file `name` (or <stdin> when it is empty). A REPL entry is a
// single statement whose value, if any, is printed. Returns one of LC_*.
int lc_python_exec(const char *source, size_t length, int repl, const char *name, size_t name_length) {
    job.source = source;
    job.length = length;
    job.name = name;
    job.name_length = name_length;
    job.repl = repl;
    job.status = LC_ERROR;
    call_on_stack(execute, stack_top);
    return job.status;
}

// `source` must end with a NUL.
int lc_python_needs_more(const char *source) {
    return mp_repl_continue_with_input(source);
}
