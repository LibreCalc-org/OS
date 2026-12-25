# ulab

[ulab](https://github.com/v923z/micropython-ulab) by Zoltán Vörös and contributors, MIT
(see `LICENSE`). It is the Python app's `numpy`.

- `code` is ulab's master branch at `3b56168` (2026-12-21), which fixes operators that
  6.12.1 gets wrong. It leaves out its MicroPython build files and `numpy/io/io.c` (`load`,
  `save`, `loadtxt`, `savetxt`), which needs a file system.
- `librecalc.patch` is then applied to it (`patch -p1 -d code < librecalc.patch`): `%` takes
  the sign of the divisor, as in numpy, an in-place operator may read the array it changes,
  and an uneven nested list raises `ValueError`. Update the patch with the code.
- Its features are chosen in `vendor/micropython/port/lc_ulab_config.h`: everything but
  complex numbers, scipy, `utils` and files.
- After changing either, regenerate MicroPython's QSTRs (see `vendor/micropython/README.md`).
