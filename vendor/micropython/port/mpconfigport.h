// SPDX-License-Identifier: GPL-3.0-only
// MicroPython's configuration for LibreCalc. Changing it means regenerating
// micropython_embed (see ../README.md): the QSTRs depend on it.
#include <port/mpconfigport_common.h>

#undef MICROPY_MPHALPORT_H
#define MICROPY_MPHALPORT_H "lc_mphalport.h"

#define MICROPY_CONFIG_ROM_LEVEL (MICROPY_CONFIG_ROM_LEVEL_BASIC_FEATURES)

#define MICROPY_ENABLE_COMPILER (1)
#define MICROPY_ENABLE_GC (1)
#define MICROPY_HELPER_REPL (1)
#define MICROPY_ENABLE_SOURCE_LINE (1)
#define MICROPY_ERROR_REPORTING (MICROPY_ERROR_REPORTING_NORMAL)
#define MICROPY_STACK_CHECK (1)
#define MICROPY_KBD_EXCEPTION (1)
#define MICROPY_ENABLE_EMERGENCY_EXCEPTION_BUF (1)
#define MICROPY_EMERGENCY_EXCEPTION_BUF_SIZE (256)

#define MICROPY_LONGINT_IMPL (MICROPY_LONGINT_IMPL_MPZ)
#define MICROPY_FLOAT_IMPL (MICROPY_FLOAT_IMPL_DOUBLE)
#define MICROPY_PY_BUILTINS_COMPLEX (1)
#define MICROPY_PY_BUILTINS_STR_UNICODE (1)
#define MICROPY_PY_FSTRINGS (1)
#define MICROPY_PY_MATH (1)
#define MICROPY_PY_MATH_SPECIAL_FUNCTIONS (1)
#define MICROPY_PY_MATH_FACTORIAL (1)
#define MICROPY_PY_BUILTINS_FROZENSET (1)
#define MICROPY_PY_BUILTINS_ROUND_INT (1)
#define MICROPY_PY_REVERSE_SPECIAL_METHODS (1)
#define MICROPY_PY_ALL_SPECIAL_METHODS (1)
#define MICROPY_PY_CMATH (1)
#define MICROPY_PY_GC (1)

#define MICROPY_PY_BUILTINS_INPUT (1)
#define MICROPY_PY_RANDOM (1)
#define MICROPY_PY_RANDOM_EXTRA_FUNCS (1)
#define MICROPY_MODULE_BUILTIN_INIT (1)
#define MICROPY_MODULE_BUILTIN_SUBPACKAGES (1)
uint32_t lc_python_random_seed(void);
#define MICROPY_PY_RANDOM_SEED_INIT_FUNC (lc_python_random_seed())

// From Rust, for formatfloat.c and parsenum.c (see ../librecalc.patch).
uint64_t lc_python_shortest(double value, int *digits, int *exponent);
double lc_python_decimal(uint64_t mantissa, int exponent);

// Modules whose code lives in extmod/ or shared/, which aren't vendored. port.c has its
// own `time`.
#define MICROPY_PY_SYS_STDFILES (0)
#define MICROPY_PY_IO (0)
#define MICROPY_PY_TIME (0)

// Lets BACK interrupt a running script: port.c asks the kernel for the keys
// every few thousand jumps or returns.
void lc_python_poll(void);
#define MICROPY_VM_HOOK_COUNT (4000)
#define MICROPY_VM_HOOK_INIT static unsigned int vm_hook_divisor = MICROPY_VM_HOOK_COUNT;
#define MICROPY_VM_HOOK_POLL \
    if (--vm_hook_divisor == 0) { \
        vm_hook_divisor = MICROPY_VM_HOOK_COUNT; \
        lc_python_poll(); \
    }
#define MICROPY_VM_HOOK_LOOP MICROPY_VM_HOOK_POLL
#define MICROPY_VM_HOOK_RETURN MICROPY_VM_HOOK_POLL

#define MICROPY_HW_BOARD_NAME "NumWorks N0120"
#define MICROPY_HW_MCU_NAME "STM32H725"
