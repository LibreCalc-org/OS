# MicroPython

[MicroPython](https://github.com/micropython/micropython) by Damien P. George and
contributors, MIT (see `LICENSE`). It is the Python app's interpreter, through the
`librecalc-python` crate (`apps/python`).

- `micropython_embed` is generated from MicroPython `v1.29.0`
  (`0fd6c573ea815774668bbb16b8e197c8822368b2`) by its embed port and `generate.mk`.
  Don't edit it: `generate.mk` applies `librecalc.patch`, which limits how deep the
  compiler, comparisons and unary operators nest, and has floats read and printed exactly by
  `math/numeric`.
- `port` is LibreCalc's: the configuration (`mpconfigport.h`), the HAL header, `port.c`
  (which runs the interpreter on its own 32 KiB stack, imports scripts from storage and
  replaces the C library functions that Rust's `compiler_builtins` lacks), `modules.c`
  (Epsilon's `time`, `ion` and `kandinsky`, and `numpy` from `vendor/ulab`), `turtle.c` and
  `pyplot.c` (`matplotlib.pyplot`), written for LibreCalc after Epsilon's functions.
  `lc_ulab_config.h` chooses ulab's features. Output, drawing, keys and storage are in
  `apps/python/src`.
- `micropython_embed/extmod/modrandom.c` is MicroPython's `random`, copied by `generate.mk`.

## What the port does differently

- Scripts are the app's storage keys `name.py`: `import name` reads one. There is no
  `open` or `os`.
- `io`, `sys.stdin` and `sys.stdout` are off. `input()` reads a line in the console.
- BACK raises `KeyboardInterrupt`: the VM checks the keys every 4000 jumps or
  returns (`MICROPY_VM_HOOK_*`), `time.sleep` every 20 ms, and `ion.keydown` each time,
  unless the script asks for `KEY_BACK` itself.
- Each script runs in a new interpreter, so modules and variables of the last one are gone.
  The shell then has the script's.
- `kandinsky` draws on a 320 × 222 area below an 18-pixel bar. Its text uses
  LibreCalc's font, spaced 10 × 18 per character. Colors are parsed as on
  Epsilon. `get_pixel` reads the panel itself through the `display_pull_rect` syscall.
- `turtle` animates moves at `speed` pixels a frame (16 ms), and only while it is visible.
  A script starts with a new turtle and figure; the shell keeps them between entries.
- `matplotlib.pyplot.show()` waits until BACK, OK or EXE: the arrows move the view and
  + and - zoom. Then the figure is cleared, as in matplotlib.
- Floats are doubles, computed by the M7's double-precision FPU.

## Updating, or after changing `port/mpconfigport.h`

The QSTR tables depend on the configuration, on `port/*.c` and on ulab, so regenerate
after changing any of them:

```sh
git clone --depth 1 --branch v1.29.0 https://github.com/micropython/micropython /tmp/micropython
mkdir /tmp/mp-build
make -C /tmp/mp-build -f $PWD/vendor/micropython/generate.mk MICROPYTHON_TOP=/tmp/micropython
```

This needs `arm-none-eabi-gcc`, which preprocesses the sources with the firmware's flags.
Then update the version above, `make all`, and check the Python app in the emulator.
