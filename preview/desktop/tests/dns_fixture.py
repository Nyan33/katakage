"""An authoritative, private TCP DNS fixture. No forwarding or system DNS."""
from collections import Counter
import json
import socketserver
import struct
import subprocess
import threading

ZONE = "katakage.example"
NAMES = {
    f"missing.{ZONE}": "nxdomain",
    f"no-address.{ZONE}": "nodata",
    f"failed.{ZONE}": "servfail",
    f"found.{ZONE}": "address",
}


def name_wire(name):
    return b"".join(bytes((len(part),)) + part.encode("ascii") for part in name.split(".")) + b"\0"


def read_name(packet, cursor):
    parts = []
    while cursor < len(packet):
        size = packet[cursor]
        cursor += 1
        if size == 0:
            return ".".join(parts).lower(), cursor
        if size > 63 or cursor + size > len(packet):
            break
        parts.append(packet[cursor:cursor + size].decode("ascii"))
        cursor += size
    raise ValueError("unexpected question in the test")


def record(name, kind, content):
    return name_wire(name) + struct.pack(">HHIH", kind, 1, 0, len(content)) + content


def reply(packet):
    tx, flags, questions, answers, authority, _additionals = struct.unpack(">6H", packet[:12])
    if questions != 1 or answers != 0 or authority != 0 or flags & 0x8000:
        raise ValueError("expected one ordinary DNS lookup")
    name, end = read_name(packet, 12)
    if struct.unpack(">HH", packet[end:end + 4]) != (1, 1):
        raise ValueError("only A/IN queries are used in this fixture")
    mode = NAMES.get(name)
    if mode is None:
        raise ValueError("question outside this test's known names")
    rcode = {"nxdomain": 3, "servfail": 2, "nodata": 0, "address": 0}[mode]
    answer, soa = b"", b""
    if mode == "address":
        answer = record(name, 1, b"\x7f\0\0\1")
    elif mode in ("nxdomain", "nodata"):
        content = name_wire("ns." + ZONE) + name_wire("admin." + ZONE)
        content += struct.pack(">5I", 1, 60, 60, 60, 0)
        soa = record(ZONE, 6, content)
    # Copy the question as sent and return the authoritative response.
    header = struct.pack(">6H", tx, 0x8400 | (flags & 0x0100) | rcode,
                         1, int(bool(answer)), int(bool(soa)), 0)
    return name, header + packet[12:end + 4] + answer + soa


class OwnedDns(socketserver.ThreadingTCPServer):
    daemon_threads = True

    def __init__(self):
        self.queries = []
        self.unexpected = 0
        self.lock = threading.Lock()
        super().__init__(("127.0.0.1", 0), Handler)


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(4)
        while True:
            size = self.rfile.read(2)
            if not size:
                return
            try:
                count = struct.unpack(">H", size)[0]
                if not 16 <= count <= 1024:
                    raise ValueError("unexpected DNS length")
                name, result = reply(self.rfile.read(count))
            except (ValueError, struct.error):
                with self.server.lock:
                    self.server.unexpected += 1
                return
            with self.server.lock:
                self.server.queries.append(name)
            self.wfile.write(struct.pack(">H", len(result)) + result)
            self.wfile.flush()


def verify(binary, https_port, ca, out, work, native):
    with OwnedDns() as test:
        thread = threading.Thread(target=test.serve_forever, daemon=True)
        thread.start()
        report = out / "dns-states"
        mode = "--https-lab-native-dns-smoke" if native else "--https-lab-dns-smoke"
        try:
            subprocess.run(
                [str(binary), mode, str(https_port), str(ca), str(report), str(test.server_address[1])],
                cwd=work, timeout=40, check=True,
            )
        finally:
            test.shutdown()
            thread.join(timeout=3)
        with test.lock:
            observed = Counter(test.queries)
            unexpected = test.unexpected
        assert unexpected == 0, "unapproved DNS packet made it to the owned resolver"
        assert set(observed) == set(NAMES), observed
        assert observed[f"missing.{ZONE}"] >= 2, "Retry did not make another literal DNS query"
        (report / "dns-server-receipt.json").write_text(json.dumps({
            "resolver_endpoint": "private TCP loopback",
            "queried": dict(observed),
            "unexpected": unexpected,
            "authoritative_nxdomain_sent": True,
        }, indent=2) + "\n", encoding="utf-8")
        print("PASS the owned TCP DNS server observed all real lookups, including Retry.")
