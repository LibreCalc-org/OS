#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Writes the Epsilon-shaped userland header that external apps read to find the file system.

NumPlay and the community storage helper look for Epsilon's `epsilon_userland_t` at fixed flash
addresses (slot + 0x10000 or + 0x20000, the N0120's extra data sector). This one sits at slot +
0x20000, where the firmware keeps a 64-byte hole: the struct, then the device name.
"""

import argparse
import struct

FLASH_START = 0x90000000
HEADER_OFFSET = 0x20000
MAGIC = 0xDEC0EDFE
STORAGE_RAM = 0x24008000
STORAGE_SIZE = 42 * 1024
APPS_RAM = (0x24020000, 0x24050000)
NAME = b"LibreCalc\0"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    parser.add_argument("--apps-start", type=lambda value: int(value, 0), required=True)
    parser.add_argument("--apps-end", type=lambda value: int(value, 0), default=0x90800000)
    args = parser.parse_args()
    header = FLASH_START + HEADER_OFFSET
    name_at = header + 48
    data = struct.pack(
        "<I8s" + "I" * 9,
        MAGIC,
        b"\0" * 8,
        STORAGE_RAM,
        STORAGE_SIZE,
        args.apps_start,
        args.apps_end,
        APPS_RAM[0],
        APPS_RAM[1],
        name_at,
        name_at + len(NAME),
        MAGIC,
    )
    assert len(data) == 48
    blob = data + NAME.ljust(16, b"\0")
    assert len(blob) == 64
    with open(args.output, "wb") as file:
        file.write(blob)


if __name__ == "__main__":
    main()
