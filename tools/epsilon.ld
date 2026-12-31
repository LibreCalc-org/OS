/* SPDX-License-Identifier: GPL-3.0-only */

/* The EADK runtime for apps that Epsilon installed, placed after the shared library. It runs in
   the calling app's context, whose globals page it keeps its statics in, past the kernel's
   Epsilon headers. */
ENTRY(librecalc_epsilon_table)

PHDRS
{
  flash PT_LOAD;
  ram PT_LOAD;
}

SECTIONS
{
  .table __epsilon_flash : { KEEP(*(.epsilon_table)) } :flash
  .text : { *(.text .text.*) }
  .rodata : { *(.rodata .rodata.*) }
  .ARM.exidx : { *(.ARM.exidx .ARM.exidx.*) }
  .data : { *(.data .data.*) }
  .bss 0x24000100 (NOLOAD) : { *(.bss .bss.* COMMON) } :ram
}

ASSERT(SIZEOF(.data) == 0, "the Epsilon runtime's statics must start zeroed: nothing loads .data");
ASSERT(SIZEOF(.table) == 212, "the table doesn't match kernel/src/epsilon.rs");
ASSERT(ADDR(.bss) + SIZEOF(.bss) <= 0x24001000, "the Epsilon runtime outgrew the globals page");
