"""Exercise the actual local CLI through links, responsive cards, tables and find."""
import argparse
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib

parser = argparse.ArgumentParser()
parser.add_argument("engine", type=Path)
args = parser.parse_args()
engine = args.engine.resolve()


def rgba(path):
    binary = path.read_bytes()
    assert binary.startswith(b"\x89PNG\r\n\x1a\n")
    pos = 8
    data = b""
    while pos < len(binary):
        n = struct.unpack_from(">I", binary, pos)[0]
        typ = binary[pos + 4:pos + 8]
        payload = binary[pos + 8:pos + 8 + n]
        assert zlib.crc32(typ + payload) == struct.unpack_from(">I", binary, pos + n + 8)[0]
        if typ == b"IDAT":
            data += payload
        if typ == b"IHDR":
            w, h, depth, kind, _, _, _ = struct.unpack(">IIBBBBB", payload)
            assert (depth, kind) == (8, 2)
        pos += 12 + n
    raw = zlib.decompress(data)
    assert len(raw) == h * (1 + w * 3)
    return w, h, raw


with tempfile.TemporaryDirectory(prefix="katakage-workbench-") as name:
    folder = Path(name)
    def render(page, width, query=None):
        image = folder / "frame.png"
        mapping = folder / "frame.tsv"
        cmd = [engine, "fixtures/workbench/" + page, "--root", "fixtures",
               "--width", str(width), "--height", "620", "--out", image, "--map", mapping]
        if query is not None:
            cmd += ["--find", query]
        proc = subprocess.run(cmd, check=True, text=True, capture_output=True)
        assert not proc.stderr.strip(), proc.stderr
        return rgba(image), [x.split("\t") for x in mapping.read_text(encoding="utf-8").splitlines()]

    def rows(links):
        output = {}
        for tag, x, y, w, h, href in (l for l in links if l[0] == "link"):
            href = href.replace("\\", "/")
            output[href] = min(output.get(href, 10**9), int(y))
        return output

    wide, wide_map = render("cards.html", 830)
    narrow, narrow_map = render("cards.html", 390)
    assert wide[:2] == (830, 620) and narrow[:2] == (390, 620)
    wr, nr = rows(wide_map), rows(narrow_map)
    assert set(wr) == set(nr) == {"index.html", "workbench/typography.html", "workbench/index.html"}
    assert abs(wr["index.html"] - wr["workbench/typography.html"]) < 90
    assert nr["index.html"] < nr["workbench/typography.html"] < nr["workbench/index.html"]
    gw, gm1 = render("gallery.html", 830)
    gn, gm2 = render("gallery.html", 390)
    wgrid, ngrid = rows(gm1), rows(gm2)
    assert gw[:2] == (830, 620) and gn[:2] == (390, 620)
    assert set(wgrid) == set(ngrid) == {"index.html", "workbench/typography.html", "workbench/cards.html", "workbench/records.html", "workbench/picture.html"}
    assert abs(wgrid["index.html"] - wgrid["workbench/typography.html"]) < 90
    assert ngrid["index.html"] < ngrid["workbench/typography.html"] < ngrid["workbench/records.html"] < ngrid["workbench/cards.html"] < ngrid["workbench/picture.html"]
    table, tm = render("records.html", 700)
    found, fm = render("records.html", 700, "sandsTone")
    assert table[:2] == found[:2]
    assert table[2] != found[2]
    assert len([r for r in fm if r[0] == "find"]) == 1
    assert len([r for r in tm if r[0] == "find"]) == 0
    letters, matches = render("typography.html", 700, "École")
    assert not [r for r in matches if r[0] == "find"]  # not in this fixture
    letters, matches = render("typography.html", 700, "CAFÉ")
    assert len([r for r in matches if r[0] == "find"]) == 1
    letters, matches = render("typography.html", 700, "日本語")
    assert len([r for r in matches if r[0] == "find"]) == 1
    print("Workbench CLI: responsive flex/grid link geometry, tables, find pixels, Unicode case folding: OK")

