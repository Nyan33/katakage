"""Controlled HTTPS acceptance: own temporary certificates and IPv4 loopback only.
No public sites, persistent certificates, Windows network changes, or user profile.
"""
from __future__ import annotations

import argparse
import base64
import contextlib
import gzip
import http.server
import json
import os
from pathlib import Path
import shutil
import socket
import ssl
import struct
import subprocess
import tempfile
import threading
import time
import zlib

import dns_fixture

ARTICLE = """
<!doctype html><meta charset=utf-8><title>Katakage Reading Lab</title>
<link rel=stylesheet href="../assets/article.css">
<link rel=stylesheet href="{foreign}/foreign.css">
<base href="{foreign}/ignored/">
<script src="/must-not-run.js"></script>
<iframe src="/must-not-open.html"></iframe>
<h1>Reading Lab: Lunar Cartography</h1>
<p>Detailed coastline measurements on a synthetic test map.</p>
<img src="../assets/map.png" width=132 height=64 alt="Mint lunar map">
<img src="{foreign}/foreign.png" alt="Blocked external picture">
<img src="file:///not-a-fixture-map.png" alt="Blocked local picture">
<p><a href="second.html">Read the second article</a> · <a href="#source-note">Jump to source note</a></p>
<p><a href="notes.html">Open an unavailable title</a></p>
<p><a href="katakage://local/notes.html">Open local browser document</a></p>
<p><a href="file:///not-a-fixture.txt">Open local file URL</a></p>
<p><a href="{foreign}/forbidden.html">Open other HTTPS origin</a></p>
<p><a href="../cross">Follow cross-origin redirect</a></p>
<p><a href="../downgrade">Follow HTTP redirect</a></p>
<h2 id="source-note">Source note</h2>
"""
SECOND = """<!doctype html><meta charset=utf-8><title>Second Lab Article</title>
<link rel=stylesheet href="../assets/article.css"><h1>Inland contour lines</h1>
<p>Worked example for the second linked reading.</p>
<a href="katakage.html">Return to the first reading</a>"""
CSS = b"html{background:#193653;color:#f4eef5} img{vertical-align:middle} a{color:#ffd6e5}"
EXPECTED = {"/start", "/articles/katakage.html", "/assets/article.css", "/assets/map.png",
            "/articles/second.html", "/articles/notes.html", "/cross", "/downgrade", "/slow",
            "/unsupported", "/oversize", "/missing-redirect", "/responsive",
            "/assets/responsive.css", "/larger-article", "/identity-note", "/draft-hold", "/stop-hold",
            "/compressed-reading", "/assets/compressed.css", "/compressed-too-large", "/complex-line", "/layer-heavy", "/base/entry", "/styles/window/article.css", "/styles/plate/theme.css", "/evicted-tab", "/no-store", "/cached-landmark", "/cached-atlas", "/queued-reading", "/revalidate-style", "/assets/may-change.css", "/articles/palette.css", "/articles/map.png", "/articles/plate.webp", "/articles/unavailable-large.png"} | {f"/history/{i}" for i in range(9)}


def png():
    def chunk(t, data):
        return struct.pack(">I", len(data)) + t + data + struct.pack(">I", zlib.crc32(t + data))
    w, h = 132, 64
    pixels = b"".join(b"\0" + bytes([51, 173, 116]) * w for _ in range(h))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def certificates(openssl: Path, work: Path):
    # All keys are throwaway and deliberately kept out of receipts, uploads and
    # source control. The environment's normal trust store is never modified.
    def cmd(*args):
        env = os.environ.copy()
        env.pop("OPENSSL_CONF", None)
        subprocess.run([str(openssl), *args], cwd=work, env=env, check=True,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
    (work / "ca.cfg").write_text("""
[req]
distinguished_name=dn
x509_extensions=ca
[dn]
[ca]
basicConstraints=critical,CA:TRUE,pathlen:0
keyUsage=critical,keyCertSign,cRLSign
subjectKeyIdentifier=hash
""".strip(), encoding="ascii")
    (work / "server.cfg").write_text("""
[req]
distinguished_name=dn
[dn]
""".strip(), encoding="ascii")
    for name in ("trusted", "untrusted"):
        cmd("req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048", "-days", "2",
            "-config", "ca.cfg", "-subj", "/CN=Katakage temporary lab CA "+name,
            "-keyout", f"{name}.key", "-out", f"{name}.pem")
    for name, hostname in (("normal", "localhost"), ("mismatch", "not-localhost.invalid")):
        (work / f"{name}.cfg").write_text(
            "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\n"
            f"extendedKeyUsage=serverAuth\nsubjectAltName=DNS:{hostname}\n", encoding="ascii",
        )
        cmd("req", "-new", "-nodes", "-newkey", "rsa:2048", "-config", "server.cfg",
            "-subj", "/CN="+hostname, "-keyout", f"{name}.key", "-out", f"{name}.csr")
        cmd("x509", "-req", "-in", f"{name}.csr", "-CA", "trusted.pem", "-CAkey", "trusted.key",
            "-CAcreateserial", "-out", f"{name}.pem", "-days", "2", "-extfile", f"{name}.cfg")


class OwnedServer(http.server.ThreadingHTTPServer):
    daemon_threads = True
    block_on_close = False

    def __init__(self, work, cert, mode, foreign=None):
        self.events = []
        self.connections = 0
        self.handshake_errors = 0
        self.mode = mode
        self.foreign = foreign
        self.benchmark_path = None
        self.extra_article = ""
        self.extra_css = b""
        self.slow_done_ns = 0
        super().__init__(("127.0.0.1", 0), Handler)
        self.socket.settimeout(0.5)
        self.ssl = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.ssl.minimum_version = ssl.TLSVersion.TLSv1_2
        self.ssl.load_cert_chain(work / f"{cert}.pem", work / f"{cert}.key")
        self.thread = threading.Thread(target=self.serve_forever, daemon=True)

    @property
    def origin(self):
        return f"https://localhost:{self.server_port}"

    def get_request(self):
        conn, peer = super().get_request()
        self.connections += 1
        conn.settimeout(2.0)
        try:
            tls = self.ssl.wrap_socket(conn, server_side=True)
        except (ssl.SSLError, OSError):
            self.handshake_errors += 1
            conn.close()
            raise
        tls.fixture_connection_number = self.connections
        return tls, peer

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.shutdown()
        self.server_close()
        self.thread.join(3)


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def send(self, code, typ, bytes_, location=None, keep_open=False, compressed=False, directives=()):
        if compressed:
            bytes_ = gzip.compress(bytes_, mtime=0)
        self.send_response(code)
        if compressed:
            self.send_header("Content-Encoding","gzip")
        self.send_header("Content-Type", typ)
        self.send_header("Content-Length", str(len(bytes_)))
        self.send_header("Connection", "keep-alive" if keep_open else "close")
        if self.path == "/start":
            self.send_header("Set-Cookie", "katakage_fixture=ephemeral; Path=/; Secure")
        if location:
            self.send_header("Location", location)
        for directive in directives:
            self.send_header("Cache-Control", directive)
        self.end_headers()
        if bytes_:
            try: self.wfile.write(bytes_)
            except OSError: pass

    def do_GET(self):
        origin = self.server.origin
        foreign = self.server.foreign
        ua = self.headers
        self.server.events.append({
            "path": self.path, "time_ns": time.perf_counter_ns(), "has_cookie": "Cookie" in ua, "has_auth": "Authorization" in ua,
            "has_referer": "Referer" in ua, "loopback": self.client_address[0] == "127.0.0.1",
            "host_ok": ua.get("Host") == origin.split("://")[1], "tls": self.connection.version(),
            "fixture_connection": self.connection.fixture_connection_number,
            "accepts_gzip": "gzip" in ua.get("Accept-Encoding", ""),
            "accepts_webp": "image/webp" in ua.get("Accept", ""),
            "activation_proved": getattr(self.server, "activate_marker", None) is not None
                and self.server.activate_marker.is_file(),
        })
        if self.server.mode == "timeout":
            time.sleep(4.7)
            return self.send(200, "text/html", b"<title>Too late</title>")
        if self.server.mode == "http-status":
            if self.path == "/service-reading":
                if sum(e["path"] == self.path for e in self.server.events) == 1:
                    return self.send(503, "text/html", b"<title>Server content must not load</title>")
                return self.send(200, "text/html", b"<title>Service Reading</title><h1>Service reading recovered</h1>")
            if self.path == "/identity-wall":
                return self.send(401, "text/html", b"<title>Sign-in content must not load</title>")
            return self.send(404, "text/html", b"Unexpected fixture target")
        if self.server.mode != "fixture":
            return self.send(200, "text/html", b"<title>Unexpected responder</title><p>Foreign content must not load.</p>")
        match self.path:
            case "/start":
                self.send(302, "text/plain", b"", "/articles/katakage.html")
            case "/articles/katakage.html":
                self.send(200, "text/html; charset=utf-8", (ARTICLE.format(foreign=foreign) + self.server.extra_article).encode())
            case "/articles/second.html":
                self.send(200, "text/html", SECOND.encode())
            case "/isolation-assets":
                self.send(200, "text/html", b"<title>Restricted assets</title><link rel=stylesheet href=/isolation-style><h1>Restricted assets do not enter this page</h1><img src=/isolation-image><a href=file:///katakage-owned-absent.png>Unavailable local action</a>")
            case "/isolation-style":
                self.send(302, "text/plain", b"", foreign + "/isolated-foreign.css")
            case "/isolation-image":
                self.send(302, "text/plain", b"", "file:///katakage-owned-absent.png")
            case "/assets/article.css":
                self.send(200, "text/css", CSS + self.server.extra_css)
            case "/assets/map.png":
                self.send(200, "image/png", png())
            case "/cross":
                self.send(302, "text/plain", b"", foreign + "/redirected.html")
            case "/downgrade":
                self.send(302, "text/plain", b"", origin.replace("https:", "http:") + "/downgraded.html")
            case "/compressed-reading":
                self.send(200,"text/html", b"<title>Compressed Reading</title><link rel=stylesheet href='/assets/compressed.css'><h1>Compressed reading note</h1><img src='/assets/map.png' width=132 height=64 alt='Coast map'>", compressed=True)
            case "/assets/compressed.css":
                self.send(200, "text/css", CSS, compressed=True)
            case "/compressed-too-large":
                self.send(200, "text/html", b" " * 2_000_001, compressed=True)
            case "/base/entry":
                self.send(200, "text/html", b"<head><title>Owned Base</title><base href='/articles/'><link rel=stylesheet href='palette.css'></head><h1>Owned base reading</h1><img src='map.png' srcset='unavailable-large.png 1200w' sizes='600px' width=132 height=64 alt='Coast map'><picture><source srcset='plate.webp' type='image/webp'><img src='map.png' width=90 height=48 alt='Survey plate'></picture><p><a href='#reference-section'>Read inline reference</a></p><h2 id=reference-section>Reference details</h2><p><a href='second.html'>Read selected article</a></p><table style='border-spacing:4px;width:95%'><caption>Owned survey</caption><tbody><tr><th rowspan=2>Highland district</th><td>May average</td></tr><tr><td>June average</td></tr></tbody><tbody><tr><th>Next district</th><td>July average</td></tr></tbody></table><p class=import-proof>Document grid proof</p><p class=main-wins>Root stylesheet priority</p><section dir=ltr class=align-proof>Western article example</section><section dir=rtl class=align-proof>Eastern article example</section>")
            case "/articles/palette.css":
                self.send(302, "text/plain", b"", location="/styles/window/article.css")
            case "/styles/window/article.css":
                imports = (
                    "@import url('../plate/theme.css') screen and (min-width:500px);"
                    "@import '../plate/theme.css' screen and (min-width:500px);"
                    f"@import '{foreign}/ignored-stylesheet.css';"
                    "@import 'file:///synthetic-styles.css';"
                    "@import './article.css';"
                ).encode("ascii")
                self.send(200, "text/css", imports + CSS + b".main-wins{color:#9e86a2}.align-proof{padding-inline:4px 24px;padding-block-start:8px;text-align:left}")
            case "/styles/plate/theme.css":
                self.send(200, "text/css", b"@import 'unsupported-nested.css'; .import-proof{color:#55ae87} .main-wins{color:#dc373b}")
            case "/articles/map.png":
                self.send(200, "image/png", png())
            case "/articles/plate.webp":
                # Owned lossless 90x48 solid RGB illustration. No Pillow needed by CI.
                self.send(200, "image/webp", base64.b64decode("UklGRiQAAABXRUJQVlA4TBcAAAAvWcALAAfQts5WqP8BICH8ny9F9D/1AQA="))
            case "/evicted-tab":
                self.send(200, "text/html", b"<title>Old tab receipt</title><h1>Old tab's own observation</h1>")
            case "/no-store":
                self.send(200, "text/html", b"<h1>Private field note</h1><a href='#details'>Look at the reading details</a><h2 id=details>Observed detail</h2><a href='/cached-landmark'>Next ordinary landmark</a>", directives=("max-age=120", "No-StOrE"))
            case "/cached-landmark":
                self.send(200, "text/html", b"<h1>Ordinary public landmark</h1>", directives=("max-age=120",))
            case "/cached-atlas":
                article = "<title>Field Atlas</title><h1>Large cached field atlas</h1>"
                for i in range(680):
                    article += f"<p>Survey station {i} has its own longitude, latitude, field index, and detailed observational note.</p>"
                article += "<p><a href='/queued-reading'>Open the independent field reading</a></p>"
                self.send(200, "text/html", article.encode())
            case "/queued-reading":
                self.send(200, "text/html", b"<title>Independent reading</title><h1>Independent field reading</h1>")
            case "/revalidate-style":
                self.send(200, "text/html", b"<link rel=stylesheet href='/assets/may-change.css'><h1>Volatile style on a field note</h1><a href='/cached-landmark'>Next ordinary landmark</a>", directives=("max-age=120",))
            case "/assets/may-change.css":
                self.send(200, "text/css", b"html{background:#193653;color:#f0eaef}", directives=("no-cache",))
            case archive if archive.startswith("/history/") and archive in EXPECTED:
                number = int(archive.rsplit("/", 1)[1])
                if number == 1 and sum(e["path"] == archive for e in self.server.events) == 2:
                    return self.send(404, "text/html", b"<title>No archive for this request</title>")
                body = f"<title>Archive {number}</title><h1>Archive page {number}</h1>"
                if number == 0:
                    body += '<p><a href="#описание">К описанию</a></p>'
                    body += "".join(f"<p>Archive description line {i}. This is a repeatable scrollbar test.</p>" for i in range(65))
                    body += '<h2 id="описание">Описание архива</h2><p>Краткая заметка в конце статьи.</p>'
                self.send(200, "text/html", body.encode())
            case "/complex-line":
                self.send(200, "text/html", b"<title>Static long-line test</title><p>" + b"R" * 34_000 + b"</p>")
            case "/layer-heavy":
                source = "<title>Dense owned painting</title>" + "<div style='background-color:rgba(31,59,80,0.2)'>" * 95
                source += "<div style='height:700px'>Overlapping colored paper for the paint limit.</div>" + "</div>" * 95
                self.send(200, "text/html", source.encode("ascii"))
            case "/responsive":
                time.sleep(0.52)
                self.send(200, "text/html", b"<title>Responsive Notes</title><link rel=stylesheet href='/assets/responsive.css'><h1>Responsive research notes</h1><p>This owned test article changes palette only at a narrower CSS viewport.</p>")
            case "/assets/responsive.css":
                self.send(200, "text/css", b"html{background:#234252;color:#f0eaef} @media(max-width:680px){html{background:#4f3646}}")
            case "/draft-hold":
                time.sleep(0.7)
                self.send(200, "text/html", b"<title>Field Notes</title><h1>Waiting for field notes</h1>")
            case "/stop-hold":
                time.sleep(0.9)
                self.send(200, "text/html", b"<title>Stopped</title><h1>Late canceled response</h1>")
            case "/identity-note":
                self.connection.settimeout(8.0)
                self.send(200, "text/html", b"<title>Container Note</title><h1>Container reading note</h1><p>This test response may share its connection only within the same browser identity.</p>", keep_open=True)
            case "/larger-article":
                rows = "".join(f"<p>Notebook row {i}: Sunrise over the ridge revealed contours, stream flow, and long alternating paths across the slope.</p>" for i in range(5200))
                self.send(200, "text/html", ("<!doctype html><title>Field Notebook</title><h1>Field Notebook</h1>" + rows).encode("utf-8"))
            case "/missing-redirect":
                self.send(302, "text/plain", b"", "/articles/notes.html")
            case "/unsupported":
                self.send(200, "text/plain", b"<title>Not an HTML document</title>")
            case "/oversize":
                self.send(200, "text/html", b" " * 2_000_001)
            case "/benchmark-slow" if self.server.benchmark_path is not None:
                d = self.server.benchmark_path
                (d / "slow-in-flight").touch()
                time.sleep(1.25)
                self.send(200, "text/html", b"<title>Held original response</title>")
                stage = d / "slow-finished.writing"
                stage.write_text(str(time.perf_counter_ns()), encoding="ascii")
                stage.replace(d / "slow-finished")
            case "/slow":
                time.sleep(1.25)
                self.send(200, "text/html", b"<title>Late page</title><p>Must not replace another tab.</p>")
                self.server.slow_done_ns = time.perf_counter_ns()
            case _:
                self.send(404, "text/html", b"<title>Not found</title><p>Unsuccessful response is not a document.</p>")


def verify_dns_only(binary, fixture, foreign, work, out, native):
    before = len(fixture.events)
    dns_fixture.verify(binary, fixture.server_port, work / "trusted.pem", out, work, native)
    dns_http = [e["path"] for e in fixture.events[before:]]
    if sorted(dns_http) != ["/articles/katakage.html", "/assets/article.css", "/assets/map.png"]:
        raise RuntimeError(f"DNS results caused other HTTPS activity: {dns_http}")
    if foreign.connections or foreign.events:
        raise RuntimeError("DNS status page contacted the unrelated fixture")
    print("PASS DNS outcomes caused no additional HTTPS traffic on either owned server.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--openssl", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--native", action="store_true", help="use only on a disposable hosted desktop")
    mode.add_argument("--interactive", action="store_true", help="open a private lab only when manually requested on the intended desktop")
    parser.add_argument("--dns-only", action="store_true", help="run only the owned browser/DNS verification")
    parser.add_argument("--renderer-only", action="store_true", help="run the Linux isolated renderer test without a desktop")
    parser.add_argument("--isolated-browser", action="store_true", help="run only the Linux browser with the isolated renderer")
    opts = parser.parse_args()
    if opts.interactive and (opts.dns_only or opts.renderer_only or opts.isolated_browser):
        parser.error("verification modes cannot be combined with --interactive")
    if sum((opts.dns_only, opts.renderer_only, opts.isolated_browser)) > 1:
        parser.error("select one dedicated verification mode")
    tool = opts.openssl or (Path(cmd) if (cmd := shutil.which("openssl")) else None)
    if tool is None:
        raise RuntimeError("The test fixture needs the installed openssl executable")
    openssl, binary = tool.resolve(strict=True), opts.binary.resolve(strict=True)
    out = opts.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise RuntimeError("Use a fresh output directory")
    with tempfile.TemporaryDirectory(prefix="katakage-owned-https-") as raw, contextlib.ExitStack() as stack:
        work = Path(raw)
        certificates(openssl, work)
        foreign = stack.enter_context(OwnedServer(work, "normal", "must-not-connect"))
        wrong_host = stack.enter_context(OwnedServer(work, "mismatch", "must-not-load"))
        fixture = stack.enter_context(OwnedServer(work, "normal", "fixture", foreign.origin))
        if opts.dns_only:
            verify_dns_only(binary, fixture, foreign, work, out, opts.native)
            return
        if opts.renderer_only or opts.isolated_browser:
            command = ("--https-isolated-lab-native-smoke" if opts.native else "--https-isolated-lab-smoke") if opts.isolated_browser else "--https-isolated-renderer-smoke"
            subprocess.run([str(binary), command,
                            str(fixture.server_port), str(work / "trusted.pem"), str(out / "isolated-renderer")],
                           cwd=work, timeout=40, check=True)
            actual = sorted(e["path"] for e in fixture.events)
            wanted = sorted(["/start", "/articles/katakage.html", "/articles/second.html",
                             "/assets/article.css", "/assets/article.css", "/assets/map.png"])
            if opts.isolated_browser:
                wanted = sorted(wanted + ["/history/0", "/responsive", "/assets/responsive.css",
                                         "/isolation-assets", "/isolation-style", "/isolation-image", "/cross", "/downgrade"])
            if actual != wanted or foreign.connections or foreign.events or fixture.handshake_errors:
                raise RuntimeError(f"Unexpected requests in the isolated renderer verification: {actual}")
            if opts.isolated_browser:
                for peer, ca, suffix, detail in (
                    (fixture, "untrusted.pem", "unknown-ca", "authority is not trusted"),
                    (wrong_host, "trusted.pem", "wrong-hostname", "does not match the requested hostname"),
                ):
                    http_before = len(peer.events)
                    failures_before = peer.handshake_errors
                    connections_before = peer.connections
                    output = out / ("isolated-" + suffix)
                    mode = "--https-isolated-lab-native-certificate-smoke" if opts.native else "--https-isolated-lab-certificate-smoke"
                    subprocess.run([str(binary), mode, str(peer.server_port), str(work / ca), str(output)],
                                   cwd=work, timeout=40, check=True)
                    receipt = json.loads((output / "browser-error.json").read_text(encoding="utf-8"))
                    if detail not in receipt["details"] or "No HTTP request" not in receipt["details"]:
                        raise RuntimeError(f"Wrong isolated TLS rejection shown for {suffix}")
                    if len(peer.events) != http_before or peer.handshake_errors != failures_before + 1 or peer.connections != connections_before + 1:
                        raise RuntimeError("The fixed endpoint verifier did not stop before HTTP or allowed a retry")
                print("PASS isolated transport blocked both certificate failures without HTTP or retry.")
            return
        if opts.interactive:
            address = fixture.origin + "/start"
            print("Private loopback fixture. Paste this into Katakage's address field:", flush=True)
            print(address, flush=True)
            print("Close the Katakage window to stop the fixture. The test CA is not installed.", flush=True)
            child = subprocess.Popen([str(binary), "--https-lab", str(fixture.server_port), str(work / "trusted.pem")], cwd=work)
            try:
                code = child.wait()
                if code:
                    raise RuntimeError(f"The interactive lab browser exited with {code}")
            finally:
                if child.poll() is None:
                    child.terminate()
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait()
            return
        fixture.activate_marker = out / "article" / "activate-queued"
        mode = "--https-lab-native-smoke" if opts.native else "--https-lab-smoke"
        common = [str(binary), mode, str(fixture.server_port), str(work / "trusted.pem"), str(out / "article")]
        code = subprocess.run(common, cwd=work, timeout=65, check=False).returncode
        if code:
            raise RuntimeError(f"Own address and article test failed: {code}")
        reqs = set(e["path"] for e in fixture.events)
        if reqs != EXPECTED:
            raise RuntimeError(f"Unexpected controlled traffic {sorted(reqs)}")
        rows = list(fixture.events)
        second_hits = [e["time_ns"] for e in rows if e["path"] == "/articles/second.html"]
        if len(second_hits) != 4 or not (second_hits[1] < fixture.slow_done_ns < second_hits[2]):
            raise RuntimeError("The replacement tab waited behind the cancelled HTTP response")
        if foreign.connections or foreign.events:
            raise RuntimeError("Cross-origin address, redirect or asset reached the other server")
        for peer, ca, suffix in ((fixture, "untrusted.pem", "unknown-ca"),
                                 (wrong_host, "trusted.pem", "wrong-hostname")):
            before = len(fixture.events) + len(wrong_host.events)
            connections_before = peer.connections
            tls_fail_before = peer.handshake_errors
            subprocess.run([str(binary), "--https-lab-certificate-smoke", str(peer.server_port),
                            str(work / ca), str(out / suffix)], cwd=work, timeout=40, check=True)
            after = len(fixture.events) + len(wrong_host.events)
            details = json.loads((out / suffix / "browser-error.json").read_text(encoding="utf-8"))["details"]
            expected = "authority is not trusted" if suffix == "unknown-ca" else "does not match the requested hostname"
            if expected not in details or "No HTTP request" not in details:
                raise RuntimeError(f"The browser did not explain verifier rejection for {suffix}")
            if before != after or peer.connections <= connections_before or peer.handshake_errors <= tls_fail_before:
                raise RuntimeError("Expected a genuine failed TLS handshake before any HTTP request")
        # A port that is correctly assigned but not listening creates an actual
        # transport failure. It does not imitate an unavailable DNS resolver.
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as closed:
            if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                closed.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            closed.bind(("127.0.0.1", 0))
            subprocess.run([str(binary), "--https-lab-network-smoke", str(closed.getsockname()[1]),
                            str(work / "trusted.pem"), str(out / "connection-refused")],
                           cwd=work, timeout=40, check=True)
        timed_out = stack.enter_context(OwnedServer(work, "normal", "timeout"))
        subprocess.run([str(binary), "--https-lab-timeout-smoke", str(timed_out.server_port),
                        str(work / "trusted.pem"), str(out / "response-timeout")], cwd=work, timeout=40, check=True)
        if len(timed_out.events) != 2 or not all(e["path"] == "/start" for e in timed_out.events):
            raise RuntimeError("The live request and one Retry must both time out at the owned TLS server")
        service = stack.enter_context(OwnedServer(work, "normal", "http-status"))
        mode = "--https-lab-native-http-smoke" if opts.native else "--https-lab-http-smoke"
        subprocess.run([str(binary), mode, str(service.server_port), str(work / "trusted.pem"),
                        str(out / "http-status")], cwd=work, timeout=40, check=True)
        if [e["path"] for e in service.events] != ["/service-reading", "/service-reading", "/identity-wall", "/service-reading", "/service-reading"]:
            raise RuntimeError("The service fixture missed explicit Retry or tried an automatic/exhausted replay")
        if any(e["has_auth"] or e["has_cookie"] or e["has_referer"] for e in service.events):
            raise RuntimeError("The controlled browser sent credentials, cookies or referrers")
        large = stack.enter_context(OwnedServer(work, "normal", "fixture", foreign.origin))
        subprocess.run([str(binary), "--https-lab-large-smoke", str(large.server_port),
                        str(work / "trusted.pem"), str(out / "large-viewport")], cwd=work, timeout=40, check=True)
        large_proof = json.loads((out / "large-viewport" / "large-frame.json").read_text(encoding="utf-8"))
        if large_proof["physical_pixels"] <= 2_500_000 or large_proof["worker_frames"] != 1 or foreign.connections:
            raise RuntimeError("Large first paint did not stay in the background and inside its allowed origin")
        disabled = stack.enter_context(OwnedServer(work, "normal", "fixture", foreign.origin))
        subprocess.run([str(binary), "--https-lab-disabled-smoke", str(disabled.server_port),
                        str(work / "trusted.pem"), str(out / "ordinary-no-network")], cwd=work, timeout=40, check=True)
        disabled_proof = json.loads((out / "ordinary-no-network" / "disabled-network.json").read_text(encoding="utf-8"))
        if disabled.connections or disabled.events or not disabled_proof.get("lab_not_enabled"):
            raise RuntimeError("The ordinary launch contacted the owned HTTPS server without explicit authority")
        archive_counts = [sum(e["path"] == f"/history/{i}" for e in rows) for i in range(9)]
        if archive_counts != [2,3,1,1,1,1,1,1,1]:
            raise RuntimeError(f"History did not refetch only the two evicted entries and retry the failed response: {archive_counts}")
        if sum(e["path"] == "/evicted-tab" for e in rows) != 2:
            raise RuntimeError("Selecting the evicted tab did not request its own old page exactly once")
        for route, total in (("/no-store", 2), ("/revalidate-style", 2), ("/assets/may-change.css", 2), ("/cached-landmark", 3), ("/cached-atlas", 1)):
            if sum(e["path"] == route for e in rows) != total:
                raise RuntimeError(f"Incorrect transient and warm history reuse for {route}")
        for route in ("/articles/palette.css", "/styles/window/article.css", "/styles/plate/theme.css"):
            if sum(e["path"] == route for e in rows) != 1:
                raise RuntimeError(f"CSS must resolve once from the stylesheet's final approved location: {route}")
        for route in ("/articles/map.png", "/articles/unavailable-large.png"):
            if sum(e["path"] == route for e in rows) != 1:
                raise RuntimeError(f"Responsive image fallback changed the bounded resource receipt: {route}")
        queued = [e for e in rows if e["path"] == "/queued-reading"]
        if len(queued) != 1 or not queued[0]["activation_proved"]:
            raise RuntimeError("The deferred tab made a request before the browser actually selected it")
        webp = [e for e in rows if e["path"] == "/articles/plate.webp"]
        if len(webp) != 1 or not webp[0]["accepts_webp"]:
            raise RuntimeError("The live controlled request did not accept the authorized WebP illustration")
        identity_connections = [e["fixture_connection"] for e in rows if e["path"] == "/identity-note"]
        if len(identity_connections) != 5 or identity_connections[0] != identity_connections[1] or identity_connections[2] != identity_connections[3] or identity_connections[0] == identity_connections[2] or identity_connections[0] != identity_connections[4]:
            raise RuntimeError("The live fixture did not keep separate sockets per identity and reuse Default across workspaces")
        gzip_routes = {"/compressed-reading", "/assets/compressed.css", "/compressed-too-large"}
        accepted = [e for e in rows if e["path"] in gzip_routes]
        if len(accepted) != 3 or not all(e["accepts_gzip"] for e in accepted):
            raise RuntimeError("The browser did not negotiate and validate the controlled gzip responses")
        if sum(e["path"] == "/responsive" for e in rows) != 1:
            raise RuntimeError("Resizing during the initial request must re-layout the same response, not fetch it again")
        if sum(e["path"] == "/articles/notes.html" for e in rows) != 3:
            raise RuntimeError("The missing page must be requested once, once via Retry, and once after a redirect")
        verify_dns_only(binary, fixture, foreign, work, out, opts.native)
        for name in ("article", "unknown-ca", "wrong-hostname", "connection-refused", "response-timeout", "http-status", "large-viewport", "dns-states"):
            proof = json.loads((out / name / "transport-reaped.json").read_text(encoding="utf-8"))
            if proof != {"distinct_verified_process": True, "joined_and_reaped": True}:
                raise RuntimeError(f"No reaped per-session transport child for {name}")
        expected_tls = {"TLSv1.2", "TLSv1.3"}
        if not all(e["loopback"] and e["host_ok"] and e["tls"] in expected_tls
                   and not (e["has_cookie"] or e["has_auth"] or e["has_referer"]) for e in rows):
            raise RuntimeError("Lab traffic broke loopback, validated TLS or privacy assumptions")
        (out / "https-receipt.json").write_text(json.dumps({
            "entry": "ordinary address field (typing and Return)",
            "surface": "own Winit surface" if opts.native else "offscreen exact desktop component",
            "requests": sorted(reqs),
            "replacement_started_before_cancelled_response": True,
            "background_layout_was_observed_and_cancelled": True,
            "resized_article_frame_relaid_out": True,
            "newer_omnibox_draft_survived_older_response": True,
            "stop_button_left_previous_page_intact": True,
            "kept_alive_within_container_not_shared_between_containers": True,
            "same_identity_keeps_connection_across_workspaces": True,
            "cross_origin_tcp_connections": 0,
            "cross_origin_http_requests": 0,
            "unknown_ca_http_requests": 0,
            "wrong_hostname_http_requests": 0,
            "connection_refused": "real reserved but non-listening loopback port",
            "not_found_requests": 3,
            "dns": "not exercised; IPv4 loopback is pinned",
            "public_web_requests": 0,
            "distinct_transport_processes_reaped": 9,
            "large_verified_worker_bitmap": large_proof,
            "ordinary_launch_created_no_tls_or_http_to_the_owned_server": True,
            "verified_http_service_and_sign_in_responses_distinct": True,
            "owned_transport_restarted_only_on_explicit_action_and_bounded": True,
            "known_certificate_reasons_rendered": True,
            "verified_address_details_hide_for_drafts_or_errors": True,
            "known_overdraw_limit_denied_without_a_partial_article": True,
            "verified_response_timeout": True,
            "decoded_gzip_html_and_css_and_enforced_representation_limit": True,
            "render_budget_returns_error_not_partial_page": True,
            "same_origin_document_base_keeps_actual_response_address": True,
            "evicted_back_and_forward_refetch_correct_entries_with_scroll": True,
            "history_error_retry_preserves_original_forward_timeline": True,
            "restored_tab_clears_previous_frame_and_semantics": True,
            "verified_article_table_reserves_spanning_row_and_column": True,
            "direct_css_import_uses_final_approved_stylesheet_location": True,
            "remote_image_draws_plain_approved_src_when_srcset_variant_is_missing": True,
            "verified_static_webp_illustration_in_real_frame": True,
            "middle_click_queues_only_approved_address_until_activating_same_identity_tab": True,
            "html_no_store_and_style_no_cache_require_history_refetch": True,
            "large_cached_history_prepares_off_ui_and_cancels_without_new_http": True,
            "tls_versions": sorted(set(e["tls"] for e in rows)),
        }, indent=2), encoding="utf-8")
    print("PASS controlled HTTPS: regular UI field, own validated TLS fixture, zero cross-origin, wrong CA, or wrong host HTTP traffic.")


if __name__ == "__main__":
    main()
