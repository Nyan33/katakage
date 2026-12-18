#!/usr/bin/env python3
"""Verify the program's own Winit compositor surface, never the user's desktop."""
import argparse
import json
from pathlib import Path
import platform
import struct
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    binary, output = args.binary.resolve(strict=True), args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    # A previous success must not satisfy this run. Working/data files stay in a private temp dir.
    with tempfile.TemporaryDirectory(prefix="katakage-native-window-") as cwd:
        fresh = Path(cwd) / "frames"
        subprocess.run([str(binary), "--native-window-smoke", str(fresh)], cwd=cwd,
                       check=True, timeout=70)
        receipt_path = fresh / "native-receipt.json"
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        expected = {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}[platform.system()]
        assert receipt["platform"] == expected and receipt["backend"] == "Slint Winit"
        frames = receipt["frames"]
        required = ["native-new-tab.png", "native-document.png", "native-narrow.png"]
        assert [f["file"] for f in frames] == required
        for f, name in zip(frames, required):
            data = (fresh / name).read_bytes()
            assert data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR"
            width, height = struct.unpack(">II", data[16:24])
            assert (width, height) == (f["physical_width"], f["physical_height"])
            assert 0.3 < f["scale"] < 10 and f["distinct_sample_colors_at_least"] >= 16
            (output / name).write_bytes(data)
        assert frames[-1]["physical_width"] / frames[-1]["scale"] < 400
        assert frames[0]["physical_width"] > frames[-1]["physical_width"]
        (output / receipt_path.name).write_text(json.dumps(receipt, indent=2), encoding="utf-8")
    print("Verified three snapshots from Katakage's own native window. Input was local app dispatch, not physical hardware.")


if __name__ == "__main__":
    main()
