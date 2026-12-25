# Eigenmath

[Eigenmath](https://github.com/georgeweigt/eigenmath) by George Weigt, BSD 2-Clause
(see `LICENSE`). It is Calcul's computer algebra system, through the
`librecalc-eigenmath` crate (`math/eigenmath`). It is linked once, into the shared
library (`ui/library`); apps call it there, and its globals live in the last 512 bytes of the
calling app's globals page (`tools/shared_ram.ld`).

- `eigenmath.c` is generated from upstream's amalgamated `eigenmath.c` at commit
  `7fd263512b89458393cd3238fda05994af3efb67` (2026-11-28) by `port.py`. Don't edit it.
- `port.h` and `port.c` replace the C library, which LibreCalc doesn't have. The rest
  of it (`malloc`, the maths functions Rust's `compiler_builtins` lacks, `%g`) is in
  `math/eigenmath/src/libc.rs`.
- `port_atoms.h` is what LibreCalc adds to Eigenmath itself. It is included at the end of
  `eigenmath.c`, because it needs its types.

## What `port.py` changes

- The `#include`s of the C library become `#include "port.h"`.
- The sizes (`STACKSIZE`, `BLOCKSIZE`, `MAXBLOCKS`, `BUCKETSIZE`, `STRBUFLEN`) move to
  `port.h` and shrink to fit an app: about 75 KiB to start, plus up to 128 KiB of atoms.
- The shared library's statics must fit in 512 bytes of the app's globals page, so
  `stack`, `symtab`, `binding`, `usrfunc` and `strbuf` become pointers, which `port.c`
  allocates.
- The read-only tables become `const`, so they stay in flash.
- `main`, `printbuf` and `readfile` are removed: `port.c` provides them.
- `eval_nib` also stops when the C stack runs low (`port_stack_low`). Eigenmath runs on
  its own 40 KiB stack.
- Running out of memory no longer ends the process, so everything the failed evaluation held
  is freed: `port.c` keeps a list of the bignums, and buffers in globals are never left
  dangling.
- Sizes of matrices are checked before they wrap around, and `minor` refuses column 0.
- `factorial` multiplies one bignum instead of making an atom for every factor.
- `gc` also runs inside an evaluation: `port_untag_c_stack` first marks what the C stack still
  refers to.
- BACK and HOME stop an evaluation (`port_poll`).
- Roots and logarithms use the principal angle, so that `sqrt(-cos(2))` and `log(cos(2))` are
  right (`port_polar`), and `(a^b)^c` only becomes `a^(b c)` when that is the same number.
- `nroots` uses LibreCalc's own root finder (`port_roots`).
- `gcd`, `lcm`, `arg`, `mag`, `arccosh` and `tan` give the right result, or an error, for every
  number; fractions of large integers no longer overflow.
- `*` and `^` typed by the user multiply and raise matrices (`port_matrix_product`,
  `port_matrix_power`); `hadamard` still multiplies element by element.
- `sum` and `prod` accept empty ranges, and leave their index as it was after an error.
- Two wrong entries of the table of integrals are corrected.

## Updating

```sh
git clone https://github.com/georgeweigt/eigenmath /tmp/eigenmath
python3 vendor/eigenmath/port.py /tmp/eigenmath/eigenmath.c > vendor/eigenmath/eigenmath.c
```

`port.py` stops if one of its changes no longer applies exactly once. Then update the
commit above, build, and check Calcul (`make visual-test` has a `cas` scenario).
