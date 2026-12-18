#!/usr/bin/env python3
"""Compare supplied approved PNGs and real --visual-audit frames. Python, Pillow, tesseract."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess

from PIL import Image, ImageDraw, ImageOps

PAIRS = [
    ("01-Katakage-Classic.png", "01-classic-1440.png"),
    ("02-Katakage-Minimal.png", "02-minimal-1440.png"),
    ("03-Katakage-Clock-Settings.png", "03-settings-1440.png"),
]
# Labels are checked *in their approved positions*, not just somewhere in the window.
REGIONS = {
    "Layout": (396, 194, 477, 233),
    "Wallpaper": (396, 259, 509, 295),
    "Clock font": (396, 378, 510, 417),
    "Time format": (396, 714, 511, 754),
}
V2_REFERENCE_SHA = "9a4e44ec9be90fabfe8e02adf45697900710d9995d4777a82120e7e6d6bb8352"


def ocr(im, region):
    gray = ImageOps.invert(im.crop(region).convert("L"))
    gray = gray.resize((gray.width * 3, gray.height * 3))
    buf = io.BytesIO()
    gray.save(buf, format="PNG")
    out = subprocess.run(["tesseract", "stdin", "stdout", "--psm", "7"],
                         input=buf.getvalue(), capture_output=True, check=True)
    return " ".join(out.stdout.decode().split())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("approved", type=Path)
    parser.add_argument("captured", type=Path)
    parser.add_argument("output", type=Path)
    a = parser.parse_args()
    a.output.mkdir(parents=True, exist_ok=True)
    ref = a.approved / PAIRS[-1][0]
    if hashlib.sha256(ref.read_bytes()).hexdigest() != V2_REFERENCE_SHA:
        raise SystemExit("Wrong settings ref: use the full-size approved v2, not the old thumbnail.")
    sheet = Image.new("RGB", (890, 870), "#efefed")
    draw = ImageDraw.Draw(sheet)
    draw.text((8, 5), "Approved design (left)", fill="black")
    draw.text((453, 5), "Actual native UI, software-rendered (right)", fill="black")
    for row, pair in enumerate(PAIRS):
        for col, path in enumerate((a.approved / pair[0], a.captured / pair[1])):
            im = Image.open(path).convert("RGB")
            if im.size != (1440, 900):
                raise SystemExit(f"{path.name}: expected logical 1440x900; got {im.size}")
            im.thumbnail((432, 270), Image.Resampling.LANCZOS)
            sheet.paste(im, (8 + 444 * col, 24 + row * 280))
    result = {}
    for path in (ref, a.captured / PAIRS[-1][1], a.captured / "05-local-photo-1440.png"):
        im = Image.open(path)
        got = [ocr(im, r) for r in REGIONS.values()]
        result[path.name] = got
        if [x.casefold() for x in got] != [x.casefold() for x in REGIONS]:
            raise SystemExit(f"{path.name}: unexpected labels in approved geometry: {got}")
    sheet.save(a.output / "comparison.jpg", quality=93)
    print(json.dumps({"reference_sha256": V2_REFERENCE_SHA, "labels_in_place": result,
                      "method": "component geometry + OCR; visual review still required, not OS pixel parity"}, indent=2))


if __name__ == "__main__":
    main()
