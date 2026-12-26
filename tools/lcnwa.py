#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Links NumWorks external apps (.nwa) for LibreCalc, and installs them.

A .nwa is a relocatable object; like nwlink, this links it together with an EADK runtime,
LibreCalc's from `make eadk`. Apps go on 64 KiB sectors, either in the space between the
firmware and storage (slot A), or in slot B, which then holds apps instead of a second firmware.

Over USB, while the calculator shows Home (the calculator asks where to put the app):

    lcnwa.py install game.nwa [--slot-a | --slot-b]
    lcnwa.py install game.lca
    lcnwa.py list
    lcnwa.py delete Game

`build` makes an .lca: the app linked once, with the list of words that hold its own address, so
that it installs at any address without a linker:

    lcnwa.py build game.nwa -o game.lca
    lcnwa.py build game.nwa=data.bin -o game.lca       (with external data)

`icon` turns a 55 × 56 PNG into the icon object an app links in (like nwlink png-icon-o):

    lcnwa.py icon icon.png -o icon.o

`dfu` packs apps into a DFU file for the bootloader's DFU mode instead, replacing every app in
that slot (for example `dfu-util -a 0 -D apps.dfu`):

    lcnwa.py dfu game.nwa other.nwa -o apps.dfu [--slot-b]
"""

import argparse
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pack_dfu import build_dfu  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
IN_SDK = (ROOT / "VERSION").exists()
EADK = ROOT / "lib" / "eadk.a" if IN_SDK else ROOT / "build" / "eadk.a"
FIRMWARE = ROOT / "librecalc-firmware.bin" if IN_SDK else ROOT / "build" / "librecalc-firmware.bin"
NO_EADK = "pass --eadk" if IN_SDK else "run `make eadk`"
FLASH_START = 0x90000000
STORAGE_START = 0x903C0000
SLOT_B = range(0x90400000, 0x90800000)
SECTOR = 64 * 1024
MAGIC = 0xDEC0BEBA
HEADER = struct.Struct("<8I")
# NWA_RAM in hardware/src/mmio.rs: the kernel gives a running app this RAM.
RAM_START = 0x24020000
RAM_LENGTH = 192 * 1024

LINKER_SCRIPT = """
MEMORY {{
  FLASH (rx) : ORIGIN = {flash:#x}, LENGTH = {flash_length:#x}
  RAM (rwx) : ORIGIN = {ram:#x}, LENGTH = {ram_length:#x}
}}

ENTRY(_start);

SECTIONS {{
  .eadk_app_info ORIGIN(FLASH) : {{
    LONG(0xDEC0BEBA);
    KEEP(*(.rodata.eadk_api_level))
    LONG(ADDR(.rodata.eadk_app_name) - ORIGIN(FLASH));
    LONG(SIZEOF(.rodata.eadk_app_icon));
    LONG(ADDR(.rodata.eadk_app_icon) - ORIGIN(FLASH));
    LONG(_start - ORIGIN(FLASH));
    LONG(_eadk_app_end - ORIGIN(FLASH));
    LONG(0xDEC0BEBA);
  }} >FLASH
  .rodata.eadk_app_name : {{ KEEP(*(.rodata.eadk_app_name)) }} >FLASH
  .rodata.eadk_app_icon : {{ KEEP(*(.rodata.eadk_app_icon)) }} >FLASH
  .text : {{ . = ALIGN(4); *(.text) *(.text.*) }} >FLASH
  .rodata : {{ *(.rodata) *(.rodata.*) }} >FLASH
  .data : {{
    . = ALIGN(4);
    _data_section_start_flash = LOADADDR(.data);
    _data_section_start_ram = .;
    *(.data) *(.data.*)
    _data_section_end_ram = .;
  }} >RAM AT >FLASH
  /* Unlike nwlink, the size includes .data, so the next app cannot start inside it. */
  _eadk_app_end = LOADADDR(.data) + SIZEOF(.data);
  .bss (NOLOAD) : {{
    . = ALIGN(4);
    _bss_section_start_ram = .;
    *(.bss) *(.bss.*) *(COMMON)
    _bss_section_end_ram = .;
  }} >RAM
  .heap (NOLOAD) : {{
    _heap_start = .;
    . = ORIGIN(RAM) + LENGTH(RAM);
    _heap_end = .;
  }} >RAM
}}

ASSERT(SIZEOF(.eadk_app_info) == 32, "Missing api level. Please define a .rodata.eadk_api_level section.");
ASSERT(SIZEOF(.rodata.eadk_app_name) > 0, "Missing app name. Please define a .rodata.eadk_app_name section.");
ASSERT(SIZEOF(.rodata.eadk_app_icon) > 0, "Missing app icon. Please define a .rodata.eadk_app_icon section.");
"""


def llvm_tool(name):
    """ld.lld or llvm-objcopy, from PATH or else from the Rust toolchain that builds LibreCalc."""
    found = shutil.which(name)
    if found:
        return [found]
    rust_name = {"ld.lld": "rust-lld", "llvm-objcopy": "rust-objcopy"}[name]
    try:
        sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
        host = subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        sys.exit(f"lcnwa: {name} not found, and no Rust toolchain to take {rust_name} from")
    path = Path(sysroot, "lib", "rustlib", host, "bin", rust_name)
    if not path.exists():
        sys.exit(f"lcnwa: {name} not found in PATH or at {path}")
    return [str(path), "-flavor", "gnu"] if rust_name == "rust-lld" else [str(path)]


def run(command, cwd=None, hint=None):
    result = subprocess.run(command, cwd=cwd, capture_output=True, text=True, errors="replace")
    if result.returncode != 0:
        message = hint(result.stderr) if hint else None
        message = message or f"{Path(command[0]).name} failed:\n{result.stderr.strip()}"
        sys.exit(f"lcnwa: {message}")


def external_data_object(data, directory):
    # objcopy names the symbols after the input file, so give it a fixed name like nwlink does.
    shutil.copyfile(data, directory / "input.dat")
    run(llvm_tool("llvm-objcopy") + [
        "-I", "binary", "-O", "elf32-littlearm",
        "--rename-section", ".data=.rodata.eadk_external_data,alloc,load,readonly,data,contents",
        "--redefine-sym", "_binary_input_dat_start=_eadk_external_data_start",
        "--redefine-sym", "_binary_input_dat_size=_eadk_external_data_size",
        "--strip-symbol", "_binary_input_dat_end",
        "input.dat", "extra-data.o",
    ], cwd=directory)
    return directory / "extra-data.o"


def app_name(image):
    start = HEADER.unpack_from(image)[2]
    return image[start:image.index(0, start)].decode(errors="replace")


def link(nwa, data, eadk, address, end, directory):
    script = directory / "linker.ld"
    script.write_text(LINKER_SCRIPT.format(
        flash=address, flash_length=end - address, ram=RAM_START, ram_length=RAM_LENGTH))
    inputs = [str(nwa), str(eadk)]
    if data:
        inputs.append(str(external_data_object(data, directory)))
    elf, binary = directory / "app.elf", directory / "app.bin"

    def hint(errors):
        if "_eadk_external_data" in errors:
            return f"{nwa} uses external data: pass it as {nwa}=FILE"
        if ".init_array" in errors:
            return f"{nwa} has C++ objects with constructors that run at startup, which apps can't use"

    # lc_* are weak in librecalc.h, and a weak reference alone never pulls an archive member in.
    run(llvm_tool("ld.lld") + ["--script", str(script), "--gc-sections", "--allow-multiple-definition",
                               "--undefined-glob", "lc_*", "-z", "execstack",
                               *inputs, "-o", str(elf)], hint=hint)
    run(llvm_tool("llvm-objcopy") + ["-O", "binary", str(elf), str(binary)])
    image = binary.read_bytes()
    magic, api_level, name, _, _, _, size, magic_end = HEADER.unpack_from(image)
    if (magic, magic_end) != (MAGIC, MAGIC) or size != len(image):
        sys.exit(f"lcnwa: {nwa} did not link into a valid app")
    name = app_name(image)
    if not name.isprintable():
        sys.exit(f"lcnwa: the name of {nwa} has a line break or another control character: {name!r}")
    return image, name, api_level


ICON_SIZE = (55, 56)


def lz4_block(data):
    """A greedy LZ4 block, the compression Epsilon's icons use."""
    out, literals, at, table = bytearray(), 0, 0, {}

    def length(value):
        while value >= 255:
            out.append(255)
            value -= 255
        out.append(value)

    def sequence(start, end, match=None):
        count = end - start
        token = min(count, 15) << 4 | (min(match[1] - 4, 15) if match else 0)
        out.append(token)
        if count >= 15:
            length(count - 15)
        out.extend(data[start:end])
        if match:
            out.extend(struct.pack("<H", match[0]))
            if match[1] - 4 >= 15:
                length(match[1] - 4 - 15)

    # The format wants the last match to end 5 bytes before the end, and start 12 before it.
    while at + 12 <= len(data):
        key = data[at:at + 4]
        candidate = table.get(key)
        table[key] = at
        if candidate is None or at - candidate > 0xFFFF:
            at += 1
            continue
        size = 4
        while at + size < len(data) - 5 and data[candidate + size] == data[at + size]:
            size += 1
        sequence(literals, at, (at - candidate, size))
        at += size
        literals = at
    sequence(literals, len(data))
    return bytes(out)


def icon(png, output):
    try:
        from PIL import Image
    except ImportError:
        sys.exit("lcnwa: icon needs Pillow (pip install pillow)")
    image = Image.open(png).convert("RGB")
    if image.size != ICON_SIZE:
        sys.exit(f"lcnwa: {png} is {image.size[0]} × {image.size[1]}, icons are 55 × 56")
    rgb = image.tobytes()
    pixels = b"".join(struct.pack("<H", (r & 0xF8) << 8 | (g & 0xFC) << 3 | b >> 3)
                      for r, g, b in zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    with tempfile.TemporaryDirectory() as temporary:
        directory = Path(temporary)
        (directory / "icon.nwi").write_bytes(lz4_block(pixels))
        run(llvm_tool("llvm-objcopy") + [
            "-I", "binary", "-O", "elf32-littlearm",
            "--rename-section", ".data=.rodata.eadk_app_icon,alloc,load,readonly,data,contents",
            "--strip-all", "icon.nwi", "icon.o",
        ], cwd=directory)
        shutil.copyfile(directory / "icon.o", output)


LCA_MAGIC = b"LCA\x01"
LCA_HEADER = struct.Struct("<4sII")
MOVT = 1 << 31
# Bases to link at, 64 KiB-aligned like every app, so that only MOVT halves of addresses change.
PROBE_BASES = (0x90000000, 0x45670000)


def movt(image, at):
    """The immediate of the Thumb-2 MOVT at `at`, or None."""
    if at < 0 or at + 4 > len(image):
        return None
    first, second = struct.unpack_from("<HH", image, at)
    if first & 0xFBF0 != 0xF2C0 or second & 0x8000:
        return None
    return (first & 0xF) << 12 | (first >> 10 & 1) << 11 | (second >> 12 & 7) << 8 | second & 0xFF


def set_movt(image, at, value):
    first, second = struct.unpack_from("<HH", image, at)
    first = first & 0xFBF0 | value >> 12 & 0xF | (value >> 11 & 1) << 10
    second = second & 0x8F00 | (value >> 8 & 7) << 12 | value & 0xFF
    struct.pack_into("<HH", image, at, first, second)


def relocate(image, relocations, base):
    image = bytearray(image)
    for relocation in relocations:
        at = relocation & ~MOVT
        if relocation & MOVT:
            set_movt(image, at, (movt(image, at) + (base >> 16)) & 0xFFFF)
        else:
            (word,) = struct.unpack_from("<I", image, at)
            struct.pack_into("<I", image, at, (word + base) & 0xFFFFFFFF)
    return bytes(image)


def find_relocations(image, moved, delta):
    """Where `moved`, linked `delta` higher, differs from `image`: words and MOVTs holding addresses."""
    relocations, at = [], 0
    while at < len(image):
        if image[at] == moved[at]:
            at += 1
            continue
        done = (relocations[-1] & ~MOVT) + 4 if relocations else 0
        for start in range(max(at - 3, done), at + 1):
            word = struct.unpack_from("<I", image, start) if start + 4 <= len(image) else None
            if word and (struct.unpack_from("<I", moved, start)[0] - word[0]) & 0xFFFFFFFF == delta:
                relocations.append(start)
                break
            low, high = movt(image, start), movt(moved, start)
            if start % 2 == 0 and low is not None and high is not None and (high - low) & 0xFFFF == delta >> 16:
                relocations.append(start | MOVT)
                break
        else:
            return None, at
        at = (relocations[-1] & ~MOVT) + 4
    return relocations, None


def build_lca(nwa, data, eadk):
    """Links the app at 0 and returns (an .lca file, its name)."""
    end = SLOT_B.stop - SLOT_B.start
    with tempfile.TemporaryDirectory() as temporary:
        image, name, _ = link(nwa, data, eadk, 0, end, Path(temporary))
        probes = [link(nwa, data, eadk, base, base + end, Path(temporary))[0] for base in PROBE_BASES]
    if any(len(probe) != len(image) for probe in probes):
        sys.exit(f"lcnwa: {name} links to a different size at another address")
    relocations, failed = find_relocations(image, probes[0], PROBE_BASES[0])
    if relocations is None:
        sys.exit(f"lcnwa: {name} refers to its own address at byte {failed:#x} in a way lcnwa cannot relocate")
    if relocate(image, relocations, PROBE_BASES[1]) != probes[1]:
        sys.exit(f"lcnwa: {name} does not relocate correctly; install it with `lcnwa.py dfu`")
    table = struct.pack(f"<{len(relocations)}I", *relocations)
    return LCA_HEADER.pack(LCA_MAGIC, len(image), len(relocations)) + image + table, name


def read_lca(lca):
    try:
        magic, size, count = LCA_HEADER.unpack_from(lca)
        if magic != LCA_MAGIC or len(lca) != LCA_HEADER.size + size + 4 * count:
            raise ValueError
        image = lca[LCA_HEADER.size:LCA_HEADER.size + size]
        relocations = struct.unpack_from(f"<{count}I", lca, LCA_HEADER.size + size)
        # Before the calculator erases anything.
        relocate(image, relocations, SLOT_B.start)
        return image, relocations, app_name(image)
    except (struct.error, ValueError, TypeError):
        sys.exit("lcnwa: not an .lca file from `lcnwa.py build`, or a damaged one")


def load_app(argument, eadk):
    path, _, data = argument.partition("=")
    if path.endswith(".lca"):
        return read_lca(Path(path).read_bytes())
    if not eadk.exists():
        sys.exit(f"lcnwa: no EADK runtime at {eadk}: {NO_EADK}")
    return read_lca(build_lca(Path(path), data and Path(data), eadk)[0])


def dfu(args):
    if not args.eadk.exists():
        sys.exit(f"lcnwa: no EADK runtime at {args.eadk}: {NO_EADK}")
    if args.slot_b:
        start, end = SLOT_B.start, SLOT_B.stop
    else:
        if not args.firmware.exists():
            sys.exit(f"lcnwa: no firmware image at {args.firmware}; pass --firmware or --slot-b")
        start = -(-(FLASH_START + args.firmware.stat().st_size) // SECTOR) * SECTOR
        end = STORAGE_START

    pairs, address = [], start
    with tempfile.TemporaryDirectory() as temporary:
        for argument in args.apps:
            nwa, _, data = argument.partition("=")
            image, name, api_level = link(Path(nwa), data and Path(data), args.eadk, address, end, Path(temporary))
            if address + len(image) > end:
                hint = "" if args.slot_b else "; --slot-b gives 4 MiB"
                sys.exit(f"lcnwa: {name} does not fit: {end - address} bytes left, it needs {len(image)}{hint}")
            print(f"{address:#010x}  {len(image):>8} bytes  {name} (API level {api_level})")
            pairs.append((address, image))
            address = -(-(address + len(image)) // SECTOR) * SECTOR
    print(f"{args.output}: {end - address} bytes left in this region")
    if not args.slot_b:
        print(f"Only for the calculator that runs {args.firmware}: with another version, this file can damage "
              "the firmware. `lcnwa.py install` works with any version.")
    # The calculator looks for apps on every sector: erase the rest, so earlier apps disappear.
    pairs += [(sector, b"\xff" * 4) for sector in range(address, end, SECTOR)]
    build_dfu(pairs, args.output)


STATUS = {1: "bad request", 2: "no such app", 3: "cancelled on the calculator", 4: "not enough space",
          6: "the calculator could not install it", 7: "the calculator is busy, or the app is open"}
WRITE_SIZE = 4096
# How long the calculator may wait for its user.
ANSWER_TIMEOUT = 300


def request(device, command, name="", data=b"", patient=False):
    import lcpy
    timeout = lcpy.TIMEOUT
    if patient:
        lcpy.TIMEOUT = ANSWER_TIMEOUT
        if hasattr(device, "socket"):
            device.socket.settimeout(ANSWER_TIMEOUT)
    try:
        status, payload = lcpy.exchange(device, b"LCA2", command, name, data)
    finally:
        lcpy.TIMEOUT = timeout
        if hasattr(device, "socket"):
            device.socket.settimeout(timeout)
    if status != 0:
        detail = payload.decode(errors="replace")
        raise RuntimeError(STATUS.get(status, f"error {status}") + (f" ({detail})" if detail else ""))
    return payload


def installed(device):
    apps = []
    for line in request(device, b"L").decode(errors="replace").splitlines():
        try:
            address, size, name = line.split(" ", 2)
            apps.append((int(address, 16), int(size), name))
        except ValueError:
            continue  # the rest of a name with a line break in it
    return apps


def install(device, image, relocations, name, slot):
    print(f"{name}: choose where to install it on the calculator")
    reply = request(device, b"I", name, image[:HEADER.size] + bytes([slot]), patient=True)
    (address,) = struct.unpack("<I", reply)
    image = relocate(image, relocations, address)
    for start in range(HEADER.size, len(image), WRITE_SIZE):
        request(device, b"W", data=image[start:start + WRITE_SIZE])
        print(f"\r{name}: {min(start + WRITE_SIZE, len(image)) * 100 // len(image)}%", end="", flush=True)
    request(device, b"F")
    print(f"\r{name}: installed at {address:#010x}, {len(image)} bytes")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--eadk", type=Path, default=EADK, help="EADK runtime library")
    commands = parser.add_subparsers(dest="command", required=True)

    build = commands.add_parser("build", help="make an .lca that installs at any address")
    build.add_argument("app", metavar="APP.nwa[=DATA]")
    build.add_argument("-o", "--output", required=True, type=Path)

    usb = []
    for command, text in (("install", "install apps over USB"), ("list", "list the installed apps"),
                          ("delete", "delete an app over USB")):
        usb.append(commands.add_parser(command, help=text))
        transport = usb[-1].add_mutually_exclusive_group()
        transport.add_argument("--usb", action="store_true", help="only use a calculator plugged in over USB")
        transport.add_argument("--emulator", action="store_true", help="only use the emulator's USB/IP server")
        usb[-1].add_argument("--host", default="127.0.0.1", help="USB/IP server (default 127.0.0.1)")
        usb[-1].add_argument("--port", type=int, default=3240, help="USB/IP port (default 3240)")
    usb[0].add_argument("apps", nargs="+", metavar="APP.nwa[=DATA] | APP.lca")
    slot = usb[0].add_mutually_exclusive_group()
    slot.add_argument("--slot-a", dest="slot", action="store_const", const=1, default=0,
                      help="offer slot A first")
    slot.add_argument("--slot-b", dest="slot", action="store_const", const=2, help="offer slot B first")
    usb[2].add_argument("name")

    icon_command = commands.add_parser("icon", help="make an app's icon object from a 55 × 56 PNG")
    icon_command.add_argument("png", type=Path)
    icon_command.add_argument("-o", "--output", required=True, type=Path)

    packed = commands.add_parser("dfu", help="pack apps into a DFU file")
    packed.add_argument("apps", nargs="+", metavar="APP.nwa[=DATA]", help="apps, each with optional external data")
    packed.add_argument("-o", "--output", required=True, type=Path, help="DFU file to write")
    packed.add_argument("--slot-b", action="store_true",
                        help="install into slot B (4 MiB); this erases a firmware installed there")
    packed.add_argument("--firmware", type=Path, default=FIRMWARE,
                        help="the installed firmware image, whose size is where the apps start")
    args = parser.parse_args()

    if args.command == "dfu":
        return dfu(args)
    if args.command == "icon":
        return icon(args.png, args.output)
    if args.command == "build":
        if not args.eadk.exists():
            sys.exit(f"lcnwa: no EADK runtime at {args.eadk}: {NO_EADK}")
        nwa, _, data = args.app.partition("=")
        lca, name = build_lca(Path(nwa), data and Path(data), args.eadk)
        args.output.write_bytes(lca)
        return print(f"{args.output}: {name}, {len(lca)} bytes")

    import lcpy
    lcpy.NOT_LISTENING = "does the calculator show Home, and is LibreCalc up to date?"
    apps = [load_app(argument, args.eadk) for argument in getattr(args, "apps", [])]
    try:
        device = lcpy.open_device(args)
        if args.command == "list":
            for address, size, name in installed(device) or [(None, None, None)]:
                print(f"{address:#010x}  {size:>8} bytes  {name}" if name else "(no apps)")
        elif args.command == "delete":
            matches = [app for app in installed(device) if app[2] == args.name]
            if not matches:
                sys.exit(f"lcnwa: no app named {args.name}")
            print(f"{args.name}: confirm on the calculator")
            request(device, b"D", data=struct.pack("<I", matches[0][0]), patient=True)
            print(f"{args.name}: deleted")
        else:
            for image, relocations, name in apps:
                install(device, image, relocations, name, args.slot)
    except (OSError, ConnectionError, RuntimeError) as error:
        sys.exit(f"\nlcnwa: {error}")


if __name__ == "__main__":
    main()
