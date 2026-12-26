#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Adapts upstream eigenmath.c to LibreCalc. See README.md.

Usage: python3 port.py <upstream eigenmath.c> > eigenmath.c
"""

import re
import sys

source = open(sys.argv[1], encoding="utf-8").read()


def replace(old, new, count=1, regex=False):
    """Replaces `old` exactly `count` times, so an upstream change can't slip through."""
    global source
    found = len(re.findall(old, source, re.M)) if regex else source.count(old)
    if found != count:
        sys.exit(f"port.py: expected {count} match(es) of {old!r}, found {found}")
    source = re.sub(old, new, source, flags=re.M) if regex else source.replace(old, new)


# libc: everything comes from port.h and port.c, LibreCalc has no C library.
replace("#include <stdio.h>\n", '#include "port.h"\n')
for header in ("stdlib", "stdint", "ctype", "fcntl", "unistd", "string", "setjmp", "math", "errno", "time"):
    replace(f"\n#include <{header}.h>\n", "\n")

# Sizes are in port.h, for port.c too.
for define in ("STACKSIZE 100000", "BLOCKSIZE 10000", "MAXBLOCKS 2000", "BUCKETSIZE 100", "STRBUFLEN 1000"):
    replace(f"#define {define}", "")

# An app's globals must fit in one 4 KiB page: the big arrays move to the heap (port.c).
for name in ("stack", "symtab", "binding", "usrfunc"):
    size = "STACKSIZE" if name == "stack" else "27 * BUCKETSIZE"
    replace(f"extern struct atom *{name}[{size}];", f"extern struct atom **{name};")
    replace(f"\nstruct atom *{name}[{size}];", f"\nstruct atom **{name};")
replace("extern char strbuf[];", "extern char *strbuf;")
replace("\nchar strbuf[STRBUFLEN];", "\nchar *strbuf;")

# Read-only tables go to flash instead of RAM.
replace(r"^int primetab\[NPRIME\]", "const unsigned short primetab[NPRIME]", regex=True)
replace(r"^int symbol_unicode_tab\[", "const int symbol_unicode_tab[", regex=True)
replace(r"^char \*symbol_name_tab\[", "char *const symbol_name_tab[", regex=True)
replace(r"^char \*(integral_tab\w*)\[\]", r"char *const \1[]", count=5, regex=True)
replace(r"^char \*init_script =", "char *const init_script =", regex=True)
replace("} stab[] = {", "} const stab[] = {")
replace("struct atom *F, char **table, int n)", "struct atom *F, char *const *table, int n)", count=2)

# No console, files or process: main.c and readfile.c are replaced by port.c.
start = source.index("int\nmain(int argc, char *argv[])")
end = source.index("void\ndisplay(void)")
source = source[:start] + source[end:]
replace("void\nprintbuf(char *s, int color)\n{\n\tfputs(s, stdout);\n}\n", "")
start = source.index("char *\nreadfile(char *filename)")
end = source.index("\n}\n", start) + 3
source = source[:start] + source[end:]

# Recursion runs on a separate C stack (port.c): stop before it overflows.
replace(
    "\tif (eval_level > 1000)\n",
    "\tif (eval_level > 1000 || port_stack_low())\n",
)

# Running out of memory ends the process upstream. Here the next evaluation goes on with what is
# left, so nothing may stay allocated or half changed (port.c collects after a failure).
replace("\t\ttos = 0;\n\t\tgc(); // prep for next run\n", "")
replace("\tif (zero == NULL) {\n", "\tif (!port_ready) {\n\t\tzero = one = minusone = imaginaryunit = NULL;\n")
replace("\t\trun_init_script();\n", "\t\trun_init_script();\n\t\tport_ready = 1;\n")

# Bignums are only freed with their atom, or by the function that made them, which a failure
# stops: gc() frees all those no atom holds. It also runs when they, not atoms, fill the memory.
replace("\tu = alloc_mem((n + 1) * sizeof (uint32_t));\n", "\tu = port_bignum((n + 1) * sizeof (uint32_t));\n")
replace("\tfree(u - 1);\n", "\tport_bignum_free(u - 1);\n")
replace("\t\t\t\tmfree(p->u.q.a);\n\t\t\t\tmfree(p->u.q.b);\n", "")
replace(
    "\t\t\tif (p->tag == 0)\n\t\t\t\tcontinue;\n",
    "\t\t\tif (p->tag == 0) {\n"
    "\t\t\t\tif (p->atomtype == RATIONAL) {\n"
    "\t\t\t\t\tport_bignum_keep(p->u.q.a - 1);\n"
    "\t\t\t\t\tport_bignum_keep(p->u.q.b - 1);\n"
    "\t\t\t\t}\n"
    "\t\t\t\tcontinue;\n"
    "\t\t\t}\n",
)
replace(
    "\t\t\tfree_list = p;\n\t\t\tfree_count++;\n\t\t}\n",
    "\t\t\tfree_list = p;\n\t\t\tfree_count++;\n\t\t}\n\n"
    "\t\t// Between evaluations, memory without atoms goes back to the app.\n"
    "\t\tif (tos == 0 && free_count - others == BLOCKSIZE) {\n"
    "\t\t\tfree_list = other;\n\t\t\tfree_count = others;\n"
    "\t\t\tfree(mem[i]);\n\t\t\tmem[i--] = mem[--block_count];\n"
    "\t\t}\n\t}\n\n\tbignum_count = port_bignum_sweep();\n",
)
replace(
    "\tfree_count = 0;\n\n\tfor (i = 0; i < block_count; i++)\n\t\tfor (j",
    "\tfree_count = 0;\n\n\tfor (i = 0; i < block_count; i++) {\n"
    "\t\tstruct atom *other = free_list;\n\t\tint others = free_count;\n\n\t\tfor (j",
)
replace(
    "\tif (fcount == 0 && alloc_count > MAXBLOCKS * BLOCKSIZE / 10)\n",
    "\tif (fcount == 0 && (alloc_count > MAXBLOCKS * BLOCKSIZE / 10 || port_bignum_bytes > 32768))\n",
)

# Buffers kept in globals must not point to freed memory when their replacement doesn't fit.
replace(
    "\tstatic char *buf;\n\tstatic int len;\n",
    "\tchar *buf;\n\tint len;\n",
)
replace(
    "\tif (n > len) {\n\t\tif (buf)\n\t\t\tfree(buf);\n\t\tbuf = alloc_mem(n);\n\t\tlen = n;\n\t}\n",
    "\tport_buffer(&port_digits, n);\n\tbuf = port_digits.data;\n\tlen = port_digits.size;\n",
)
for name in ("fmt_buf", "token_buf"):
    replace(
        f"\t\tif ({name})\n\t\t\tfree({name});\n\t\t{name} = alloc_mem(m);\n",
        f"\t\tfree({name});\n\t\t{name} = NULL;\n\t\t{name}_len = 0;\n\t\t{name} = alloc_mem(m);\n",
    )
for name in ("D", "Q", "cr", "ci"):
    replace(f"\tif ({name})\n\t\tfree({name});\n", f"\tfree({name});\n\t{name} = NULL;\n")
replace(
    "\t\toutbuf = realloc(outbuf, m);\n\t\tif (outbuf == NULL)\n\t\t\texit(1);\n",
    "\t\tchar *grown = realloc(outbuf, m);\n\t\tif (grown == NULL)\n\t\t\texit(1);\n\t\toutbuf = grown;\n",
    count=2,
)

# Sizes that wrap around allocate too little.
replace("alloc_tensor(nrow * ncol)", "alloc_tensor(port_times(nrow, ncol))", count=2)
replace("alloc_tensor(nrow * mcol)", "alloc_tensor(port_times(nrow, mcol))")
replace("alloc_tensor(n * m)", "alloc_tensor(port_times(n, m))")
replace("alloc_tensor(nelem1 * nelem2)", "alloc_tensor(port_times(nelem1, nelem2))")
replace("alloc_tensor(m * n * p * q)", "alloc_tensor(port_times(port_times(m, n), port_times(p, q)))")
replace("\t\tm *= n;\n\t\tp1 = cdr(p1);\n", "\t\tm = port_times(m, n);\n\t\tp1 = cdr(p1);\n")

# minor() and minormatrix() have no column 0.
replace("|| j < 0 || j > p2->u.tensor->dim[1])", "|| j < 1 || j > p2->u.tensor->dim[1])", count=2)

# One bignum instead of an atom for every factor: 500! alone took 900 KiB.
replace(
    "\tint i, n;\n\tdouble m;\n\tstruct atom *p1;\n\n\tp1 = pop();\n\n\tif (isposint(p1)) {\n",
    "\tint i, n;\n\tdouble m;\n\tuint32_t *a, *b, *t;\n\tstruct atom *p1;\n\n\tp1 = pop();\n\n\tif (isposint(p1)) {\n",
)
replace(
    "\t\tpush_integer(1);\n\t\tfor (i = 2; i <= n; i++) {\n\t\t\tpush_integer(i);\n\t\t\tmultiply();\n\t\t}\n\t\treturn;\n",
    "\t\tif (n > 5000)\n\t\t\tstopf(\"factorial overflow\");\n"
    "\t\ta = mint(1);\n\t\tb = mint(1);\n"
    "\t\tfor (i = 2; i <= n; i++) {\n\t\t\tb[0] = i;\n\t\t\tt = mmul(a, b);\n\t\t\tmfree(a);\n\t\t\ta = t;\n\t\t}\n"
    "\t\tmfree(b);\n\t\tpush_bignum(MPLUS, a, mint(1));\n\t\treturn;\n",
)

# nroots() finds its roots in port.c, with librecalc-numeric: the secant method upstream takes a
# value below 1e-9 for 0, so small and repeated roots were far off.
start = source.index("\t// divide p(x) by leading coeff\n")
end = source.index("\tn = tos - h; // number of roots on stack\n")
source = (
    source[:start]
    + "\tport_roots(cr, ci, n);\n\n\tfor (i = 0; i < n - 1; i++) {\n"
    "\t\tpush_double(cr[i]);\n\t\tpush_double(ci[i]);\n\t\tpush(imaginaryunit);\n"
    "\t\tmultiply();\n\t\tadd();\n\t}\n\n"
    + source[end:]
)
replace("\tdouble ar, ai, d, xr, xi, yr, yi;\n\tstatic double *cr", "\tstatic double *cr")
for name in ("nfindroot", "nreduce"):
    start = source.index(f"void\n{name}(double cr[]")
    end = source.index("\n}\n", start) + 3
    source = source[:start] + source[end:]
    replace(rf"^void {name}\(.*\n", "", regex=True)

# The angle of a negative number is pi, not -pi.
replace(
    "\t\t\tif (x < 0.0)\n\t\t\t\tpush_double(-M_PI);\n",
    "\t\t\tif (x < 0.0)\n\t\t\t\tpush_double(M_PI);\n",
)
replace(
    "\t\tif (isnegativenumber(X)) {\n\t\t\tpush_symbol(PI);\n\t\t\tnegate();\n\t\t} else\n",
    "\t\tif (isnegativenumber(X))\n\t\t\tpush_symbol(PI);\n\t\telse\n",
)

# Upstream dropped gcd() and lcm().
replace(
    '"choose(n,k) = n! / k! / (n - k)!\\n"\n',
    '"choose(n,k) = n! / k! / (n - k)!\\n"\n'
    '"gcd(a,b) = test(b == 0,abs(a),gcd(b,mod(a,b)))\\n"\n'
    '"lcm(a,b) = test(a b == 0,0,abs(a b) / gcd(a,b))\\n"\n',
)

# Signs: port_atoms.h.
replace("\t// BASE is an integer?\n", "\tif (port_polar(BASE, EXPO))\n\t\treturn;\n\n\t// BASE is an integer?\n")
replace(
    "\tif (car(BASE) == symbol(POWER)) {\n\t\tpush(cadr(BASE));\n",
    "\tif (car(BASE) == symbol(POWER) && !port_complex_power(BASE, EXPO)) {\n\t\tpush(cadr(BASE));\n",
)
replace("\t// log(10) -> log(2) + log(5)\n", "\tif (port_polar(p1, NULL))\n\t\treturn;\n\n\t// log(10) -> log(2) + log(5)\n")
replace(
    "\tEXPO = pop();\n\tpower_minusone(EXPO);\n\n\t// result = sqrt",
    "\tEXPO = pop();\n\tport_unit(EXPO);\n\n\t// result = sqrt",
)
FLOAT = "\tif (hasdouble(p1)) {\n\t\tpush(p1);\n\t\tfloatfunc();\n\t\tp1 = pop();\n\t}\n\n"
start = source.index("\nlogfunc(void)\n")
at = source.index(FLOAT, start)
source = source[:at] + source[at + len(FLOAT) :]
at = source.index("\tif (iseqzero(p1)) {\n", start)
source = source[:at] + FLOAT + source[at:]
start = source.index("\narg_nib(void)\n")
at = source.index("\tif (car(p1) == symbol(ADD)) {\n", start)
source = (
    source[:at]
    + "\th = port_sign(p1);\n\tif (h) {\n\t\tif (h < 0)\n\t\t\tpush_symbol(PI);\n\t\telse\n"
    "\t\t\tpush_integer(0);\n\t\treturn;\n\t}\n\n"
    + source[at:]
)
at = source.index("\t\t\tpush_rational(1, 2);\n", at)
source = source[:at] + "\t\t\tpush_rational(port_sign(y) < 0 ? -1 : 1, 2);\n" + source[at + 24 :]
replace("\t\tsubst();\n\t\tevalf();\n\t} else\n\t\tpush(p2);\n}\n", "\t\tsubst();\n\t\tevalf();\n\t} else\n\t\tpush(p2);\n\tport_principal();\n}\n")
start = source.index("\nmagfunc_nib(void)\n")
at = source.index("\t// -1 to a power\n", start)
source = (
    source[:at]
    + "\tif (port_sign(p1) < 0) {\n\t\tpush(p1);\n\t\tnegate();\n\t\treturn;\n\t}\n\n"
    + source[at:]
)
at = source.index("\t\t\tpush(y);\n\t\t\treturn;\n", at)
source = (
    source[:at]
    + "\t\t\tpush(y);\n\t\t\tif (port_sign(y) < 0)\n\t\t\t\tnegate();\n\t\t\treturn;\n"
    + source[at + len("\t\t\tpush(y);\n\t\t\treturn;\n") :]
)
replace("\t\tpush(cadr(Y)); // x of tan(x)\n", "\t\tport_arctan_tan(cadr(Y));\n")

# arccosh() below 1: the principal value, without the digits that log(z + sqrt(z^2 - 1)) loses.
start = source.index("\narccosh(void)\n")
at = source.index("\t\t\td = acosh(d);\n\t\t\tpush_double(d);\n\t\t\treturn;\n\t\t}\n", start)
at = source.index("\t}\n", at + 50)
source = (
    source[:at]
    + "\t\tpush_double(d <= -1.0 ? acosh(-d) : 0.0);\n\t\tpush(imaginaryunit);\n"
    "\t\tpush_double(acos(d < -1.0 ? -1.0 : d));\n\t\tmultiply();\n\t\tadd();\n\t\treturn;\n"
    + source[at:]
)
old = "\t\tpush(p1);\n\t\tpush(p1);\n\t\tmultiply();\n\t\tpush_double(-1.0);\n\t\tadd();\n\t\tsqrtfunc();\n"
at = source.index(old, at)
source = (
    source[:at]
    + "\t\tpush(p1);\n\t\tpush_double(-1.0);\n\t\tadd();\n\t\tsqrtfunc();\n"
    "\t\tpush(p1);\n\t\tpush_double(1.0);\n\t\tadd();\n\t\tsqrtfunc();\n\t\tmultiply();\n"
    + source[at + len(old) :]
)

# tan() is undefined at its poles.
start = source.index("\ntanfunc(void)\n")
head, body = source[:start], source[start:]
body = body.replace("\t\td = tan(d);\n", "\t\td = port_tan(d);\n", 1)
body = body.replace("\t\td = tan(d * M_PI);\n", "\t\td = port_tan(d * M_PI);\n", 1)
body = body.replace(
    "\tcase 45:\n\tcase 225:\n",
    '\tcase 90:\n\tcase 270:\n\t\tstopf("tan: pole");\n\tcase 45:\n\tcase 225:\n',
    1,
)
source = head + body

# A fraction of which a part is too large for a double still has a value.
replace("\t\ta = mfloat(p->u.q.a);\n\t\tb = mfloat(p->u.q.b);\n\t\td = a / b;\n", "\t\td = port_ratio(p->u.q.a, p->u.q.b);\n")
replace("\tdouble a, b, d;\n\tstruct atom *p;\n\tp = pop();\n", "\tdouble d;\n\tstruct atom *p;\n\tp = pop();\n")
replace(
    "\t\ta = mfloat(p1->u.q.a);\n\t\tb = mfloat(p1->u.q.b);\n\t\tif (isnegativenumber(p1))\n"
    "\t\t\ta = -a;\n\t\tpush_double(a / b);\n",
    "\t\ta = port_ratio(p1->u.q.a, p1->u.q.b);\n\t\tpush_double(isnegativenumber(p1) ? -a : a);\n",
)
replace("\tint h, i, n;\n\tdouble a, b;\n\tstruct atom *p1;\n", "\tint h, i, n;\n\tdouble a;\n\tstruct atom *p1;\n")

# sum() and product(): nothing to add up when the upper bound is below the lower one, and the
# index gets its old value back after an error.
for name, empty in (("sum", 0), ("product", 1)):
    start = source.index(f"\neval_{name}(struct atom *p1)\n")
    stop = source.index("\n}\n", start)
    body = source[start:stop]
    for old, new in (
        ("\tsave_symbol(p2);\n", f"\tif (j > k) {{\n\t\tpush_integer({empty});\n\t\treturn;\n\t}}\n\n\tport_save_symbol(p2);\n"),
        ("\trestore_symbol();\n", "\tport_restore_symbol();\n"),
        ("\t\tif (j < k)\n\t\t\tj++;\n\t\telse\n\t\t\tj--;\n", "\t\tj++;\n"),
    ):
        if body.count(old) != 1:
            sys.exit(f"port.py: {name}: {old!r}")
        body = body.replace(old, new)
    source = source[:start] + body + source[stop:]
replace("\tif (setjmp(jmpbuf))\n\t\treturn;\n\n\ttos = 0;\n", "\tif (setjmp(jmpbuf)) {\n\t\tport_restore_symbols();\n\t\treturn;\n\t}\n\n\ttos = 0;\n")

# Garbage is also collected inside evalf(): integrals, simplify and factor ran out of memory.
replace("\tfor (i = 0; i < tos; i++)\n\t\tuntag(stack[i]);\n", "\tfor (i = 0; i < tos; i++)\n\t\tuntag(stack[i]);\n\tport_untag_c_stack();\n")
replace(
    "\tif (fcount == 0 && (alloc_count > MAXBLOCKS * BLOCKSIZE / 10 || port_bignum_bytes > 32768))\n",
    "\tif (alloc_count > (fcount ? MAXBLOCKS * BLOCKSIZE / 4 : MAXBLOCKS * BLOCKSIZE / 10) ||\n"
    "\t    port_bignum_bytes > 32768)\n",
)
replace("\tif (interrupt)\n\t\tstopf(\"interrupt\");\n", "\tport_poll(1);\n")
replace("\t\tfor (i = 2; i <= n; i++)\n\t\t\tm *= i;\n", "\t\tfor (i = 2; i <= n && m < HUGE_VAL; i++)\n\t\t\tm *= i;\n")

# Wrong entries in the table of integrals.
replace('"x arccos(a x) + sqrt(1 - a^2 x^2) / a"', '"x arccos(a x) - sqrt(1 - a^2 x^2) / a"')
replace(
    '"-x / (2 b (a + b x^2)) + arctan(sqrt(b/a) x) / (2 sqrt(a b^3))"',
    '"-x / (2 b (a + b x^2)) + arctan(sqrt(b/a) x) sqrt(b/a) / (2 b^2)"',
)

# `*` and `^` typed by the user are those of matrices. Eigenmath's own code still multiplies and
# raises element by element, through multiply_factors() and power().
replace(
    "\t\tevalg();\n\t\tp1 = cdr(p1);\n\t}\n\tmultiply_factors(tos - h);\n\texpanding++;\n",
    "\t\tevalg();\n\t\tp1 = cdr(p1);\n\t}\n\tport_matrix_product(h);\n\tmultiply_factors(tos - h);\n\texpanding++;\n",
)
replace("\tswap();\n\n\tpower();\n\n\texpanding++;\n", "\tswap();\n\n\tport_matrix_power();\n\n\texpanding++;\n")

source += '\n#include "port_atoms.h"\n'

sys.stdout.write(source)
