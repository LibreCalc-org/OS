#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Downloads every contributor's GitHub avatar named in apps/settings/src/lib.rs and stores it
# as a 32x32 LC5 picture: "LC5\0", 32 RGB565 colours, then 5 bits of palette index a pixel.
import io
import re
import sys
import urllib.request
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SETTINGS = ROOT / "apps/settings/src"
ENTRY = re.compile(r'contributor!\(\s*"([^"]+)"')


def encode(png: bytes) -> bytes:
    image = Image.open(io.BytesIO(png)).convert("RGB").resize((32, 32), Image.Resampling.LANCZOS)
    indexed = image.quantize(colors=32, method=Image.Quantize.MEDIANCUT)
    palette = indexed.getpalette()[:96]
    palette += [0] * (96 - len(palette))
    out = bytearray(b"LC5\0")
    for r, g, b in zip(palette[0::3], palette[1::3], palette[2::3]):
        out += ((r & 0xF8) << 8 | (g & 0xFC) << 3 | b >> 3).to_bytes(2, "little")
    bits = 0
    for n, index in enumerate(indexed.tobytes()):
        bits |= index << (n * 5)
    return bytes(out + bits.to_bytes(32 * 32 * 5 // 8, "little"))


def main() -> int:
    entries = ENTRY.findall((SETTINGS / "lib.rs").read_text())
    if not entries:
        print("no contributors found in apps/settings/src/lib.rs", file=sys.stderr)
        return 1
    for user in entries:
        request = urllib.request.Request(
            f"https://github.com/{user}.png?size=128", headers={"User-Agent": "librecalc-tools"}
        )
        with urllib.request.urlopen(request, timeout=30) as response:
            data = encode(response.read())
        target = SETTINGS / "img" / f"{user}.p5"
        if target.exists() and target.read_bytes() == data:
            continue
        target.write_bytes(data)
        print(f"updated {target.relative_to(ROOT)} (@{user})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
