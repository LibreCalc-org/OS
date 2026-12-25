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

sys.stdout.write(source)
