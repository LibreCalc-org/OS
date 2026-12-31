/* SPDX-License-Identifier: GPL-3.0-only */

MEMORY
{
  HEADER   : ORIGIN = 0x90000000, LENGTH = 1K
  FLASH    : ORIGIN = 0x90000400, LENGTH = 4M - 256K - 1K
  USERLAND : ORIGIN = 0x90020000, LENGTH = 48
  RAM      : ORIGIN = 0x20000000, LENGTH = 48K
  STACK    : ORIGIN = 0x2000C000, LENGTH = 16K
}

_stack_start = ORIGIN(STACK) + LENGTH(STACK);
_stack_end = ORIGIN(STACK);

ASSERT(ORIGIN(RAM) + LENGTH(RAM) <= ORIGIN(STACK), "kernel RAM overlaps kernel stack");
ASSERT(ORIGIN(STACK) + LENGTH(STACK) <= 0x20010000, "kernel outgrew its DTCM partition");
ASSERT(SIZEOF(.eps_userland) == 48, "invalid Epsilon userland header");

PROVIDE(__boot_app = 0);
PROVIDE(__apps_start = 0);
PROVIDE(__apps_end = 0);
PROVIDE(__epsilon_table = 0);

/* Leave one aligned KiB for the STM32H725 vector table. */
_stext = ORIGIN(FLASH) + 0x400;
_image_end = LOADADDR(.data) + SIZEOF(.data);

SECTIONS
{
  .image_header ORIGIN(HEADER) :
  {
    LONG(1)
    LONG(_image_end - ORIGIN(HEADER))
    LONG(0x4C41434C)
    KEEP(*(.image_header.version))
    LONG(0)
    LONG(0)
    LONG(0x4C41434C)
    LONG(_stack_start);
    LONG(Reset);
    . = ORIGIN(HEADER) + LENGTH(HEADER);
  } > HEADER

  /* Epsilon's userland header, which external apps read at slot + 0x20000. lld refuses the link
     if the kernel grows into it. */
  .eps_userland ORIGIN(USERLAND) :
  {
    KEEP(*(.eps_userland));
  } > USERLAND
}
INSERT BEFORE .vector_table;
