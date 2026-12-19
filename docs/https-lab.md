# Controlled HTTPS reading milestone

This is an isolated development fixture on the road to opening a real
Wikipedia article. It is not support for Wikipedia or the public web yet.
Katakage still performs HTML parsing, style calculation, layout, paint, text
selection and accessibility itself, with no Chromium or system webview.
Rustls and Reqwest provide standard TLS validation and HTTP framing only.

## Verification

The default desktop binary does not include the HTTPS transport. Build a
separate test binary with `cargo build --manifest-path preview/desktop/Cargo.toml
--locked --features https-lab`. The QA runner uses Python 3.10+ and an installed
OpenSSL executable to create a disposable test CA, certificates and two test
origins plus a wrong-hostname fixture. It never writes to the system trust store.

```text
python3 preview/desktop/tests/https_fixture.py PATH_TO_KATAKAGE_DESKTOP EMPTY_OUTPUT_DIR
```

This uses the real browser component offscreen. Adding `--native` opens its
own test window, appropriate only on a disposable hosted desktop or a
separately designated test desktop. The tester types an HTTPS URL into the
real address field, follows a genuine relative link, uses Back and Forward,
and verifies that a loaded stylesheet and image are in the frame. It checks
HTTP/format/size error handling, cancellation during a live transfer, no cross-origin connections, independent local
address entry and rejection of an unknown CA and wrong hostname. Only
browser-owned frames and sanitized receipts go into the output directory.

To open a manually launched fixture session with the special build, use
`katakage-desktop --https-lab PORT ABSOLUTE_CA_PEM`, then type
`https://localhost:PORT/…` into the normal address bar. This opens a window,
uses a disposable profile, and does not change the default launcher.
Only the supplied test CA is trusted in this process and normal certificate
chain and server-name checks still apply.

## Deliberate restrictions

- Only explicit `https://localhost:PORT` to an approved port above 1023, with
  the transport pinned to IPv4 loopback. No external DNS, environment proxy,
  cookies, sign-in or HTTP downgrade. Redirects are bounded and checked before
  each additional request. The desktop's usual offline game rule does not
  substitute for lab errors.
- Static HTML, external CSS, PNG/JPEG and restricted SVG only. Asset refs are
  resolved at the checked final page URL. No script, frames, meta refresh,
  CSS imports, downloaded fonts, web storage, service workers or extensions.
- Links from a web article cannot route to a selected fixture folder or to
  internal browser commands. Only browser chrome actions keep their normal
  local authority. Remote documents and assets have no local path; the
  network worker receives no filesystem roots or profile data. This is
  source/capability separation in the supported code paths, not a claim of
  a hardened OS renderer sandbox.
- Remote content remains in bounded session memory, and only the active
  container can reuse its cached articles. Back/Forward can reuse up to
  eight cached articles across the lab session without parsing their HTML again; an older evicted document
  can be typed again. No remote URL or title is written to a local profile,
  local app registration, or bookmark by the lab.

## Next milestone: real Wikipedia

The future acceptance is an actual article on `wikipedia.org`, with real
article text and image, following a second article and using Back without
switching rendering engines. That requires an explicit public-network
decision and separate work on origin/resource policy (including Wikimedia
assets), renderer and process boundaries, failure behavior, and measured
HTML/CSS compatibility. This test server is a prerequisite, not a
substitute for that milestone. Workspaces remain organizational and separate
from identity containers; neither a network milestone nor a visual control
promises Chrome extension compatibility.
