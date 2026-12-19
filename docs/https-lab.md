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
Verification also types a real HTTPS address into an ordinary launch of the
lab-capable executable and confirms the owned server receives neither TLS
connections nor HTTP requests unless the lab was enabled explicitly.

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

Browser-owned error views distinguish HTTP 404/410, a connection that did not
complete, and a rejected certificate. This does not use a server error body.
The failed approved address is shown, including an approved redirect target
where applicable, while Back restores the last successful page and its
history. Retry always revalidates the original approved address; certificate
warnings have no override or retry action. “HTTPS connection verified” refers
to the connection only and doesn't say anything broader about site safety.
A successful test article has a browser-owned connection details button beside
its exact committed address. It explains that the certificate was verified
when the page loaded, not that the site or its content is safe. The button
is absent on a different typed draft or an error; errors have their own
Details action. The lab cannot produce DNS-not-found: its IPv4 loopback address is pinned, and
an out-of-scope address, refusal or timeout is not classified as a negative DNS
result.

To open a manually launched fixture session with the special build, use
`katakage-desktop --https-lab PORT ABSOLUTE_CA_PEM`, then type
`https://localhost:PORT/…` into the normal address bar. This opens a window,
uses a disposable profile, and does not change the default launcher.
Only the supplied test CA is trusted in this process and normal certificate
chain and server-name checks still apply. A tester can also start the owned
sample manually using `https_fixture.py BINARY FRESH_OUTPUT --interactive`
(on the desired desktop). It prints the exact localhost address to paste in
the ordinary field; it removes its ephemeral certificate directory and
stops its loopback servers after the browser is closed. Automation must
use verification mode instead of opening the interactive window.

## Deliberate restrictions

- Only explicit `https://localhost:PORT` to an approved port above 1023, with
  the transport pinned to IPv4 loopback. No external DNS, environment proxy,
  cookies, sign-in or HTTP downgrade. Redirects are bounded and checked before
  each additional request. The desktop's usual offline game rule does not
  substitute for lab errors. Static web layout has an independent operation
  and text-run budget; if it is exhausted Katakage displays no partial
  document. Local fixture layout is unchanged.
- Static HTML, external CSS, PNG/JPEG, static WebP and restricted SVG only.
  WebP is decoded from approved bytes and bounded before pixel allocation;
  animated images are not enabled by this format support. Standard
  identity or a single gzip content coding is accepted, with independent
  on-wire and decoded byte budgets enforced before parsing. Asset refs are
  resolved at the checked final page URL or the first approved same-origin
  base from the document head. A foreign base grants no authority; neither
  a base nor a fragment rewrites the response address. A linked stylesheet
  can import up to eight immediate sheets using leading `@import`
  statements. The final approved stylesheet URL after redirects is the
  base for each import. The browser independently checks their exact
  declared membership and origin before rendering. Imported rules keep
  their own supported media queries and precede the linked sheet's local
  declarations. Nested/inline imports, script, frames, meta refresh,
  downloaded fonts, web storage, service workers and extensions are absent.
  An unavailable responsive image falls back to its ordinary, already
  approved and received `img src`, and then to alt text if both are missing.
  Painting never issues a new request or tries the local filesystem.
- Links from a web article cannot route to a selected fixture folder or to
  internal browser commands. Middle click or the background-link keyboard
  action queues only an approved same-origin address in the declared
  container of the foreground tab. It starts no network while in the
  background, has no saved URL, and is rechecked when you select the tab.
  Only browser chrome actions keep their normal local authority. Remote documents and assets have no local path; the
  child transport receives only one test port and PEM bytes, never the path to
  the CA, a fixture directory or a profile. Its environment is cleared (apart
  from the Windows system directory needed by the native loader). Before any
  request it validates the address, standard TLS trust and all resource URLs.
  Bounded private pipes carry only navigations, cancellations, typed failures,
  and validated static response bytes. No JS, shell command, filesystem
  capability or network policy arrives in an HTTP response. The parent
  validates the IPC receipt, origin and article's declared resource inventory,
  then constructs its own document. This process boundary is not an OS
  sandbox for the network process or the renderer. If the test child stops,
  the browser shows the committed page behind its own error and does not
  repeat the request. An explicit navigation or Retry can start a fresh
  transport at most twice, with the same pinned port and original CA
  bytes and normal verification. Exhausting recovery requires a new
  lab session rather than relaxing the policy.
- Leaving an in-flight route sends a bounded cancellation to the test process
  which drops the previous HTTP future so a replacement tab can load
  without waiting for the old server. The old server may finish work it already
  accepted; no stale results are mounted. Stop in the toolbar also leaves the
  last committed page intact. A response never replaces a newer unsubmitted
  address draft in the same tab. Only one job runs at a time and only the
  newest queued navigation is retained.
- New web articles are laid out and painted on the broker thread, including
  large viewports. The initial renderer checks cancellation during display
  operations and has a separate visible-overdraw budget. There is no
  partial-frame fallback to the UI thread after this limit. Separate
  verification exercises the real address field with an offscreen frame
  above 2.5 million physical pixels and records that the broker painted it.
  The prepared scene and viewport bitmap are accepted only for the still-active tab,
  container, viewport and scale. The broker regenerates a resized result
  from the same verified bytes, with no second HTTP request. Switching away
  cancels its CPU layout cooperatively, discarding partial scenes.
- Remote content remains in bounded session memory, and only the active
  container can reuse its cached articles. Back/Forward can reuse up to
  eight cached articles across the lab session without parsing their HTML
  again. Large retained articles use the cancelable background preparation
  lane on Back/Forward without a new network request. Small or same-document
  history stays immediate. The cache's estimated total charge is also limited (HTML, node
  metadata, resources and reusable CSS programs); it is not an RSS claim.
  Back or Forward to an evicted entry reloads its approved address without
  inserting another entry; the previously saved offset is restored if the
  final location is the same. If this request fails, Retry targets the original
  history step, not a new navigation. Verified HTTP server/access errors are
  distinct from connection and certificate failures: Details reports the real
  status, and a 401 does not trigger a credential prompt. Selecting an evicted tab reloads its own page;
  the previous tab's frame and accessibility tree are cleared before it loads.
  If an accepted document or retained resource declares `Cache-Control:
  no-store`, it is retained only for live rendering of the active tab and
  discarded when you leave it. `no-cache` is handled conservatively the same
  way because the lab does not yet support conditional revalidation. Same-page
  anchors do not fetch again; Back from a different page gets a new response.
  No remote URL or title is written to a local profile,
  local app registration, or bookmark by the lab. The transport also retains
  separate TLS/HTTP client instances per active identity container (at most
  six), with an expiring idle connection per origin. Moving a tab between
  workspaces does not change its identity. The owned keep-alive test verifies
  that a connection is reused within each container and not reused by the
  other, but is reused in a new workspace with the same container. This is
  not an anonymity claim.

## Repeatable measurements

Run the development performance fixture with the separately built lab binary:

```text
python3 preview/desktop/tests/https_benchmark.py PATH_TO_KATAKAGE_DESKTOP EMPTY_OUTPUT_DIR --count 9
```

This profiles fresh processes on the same host, not a cold-rebooted operating
system, and uses the exact offscreen UI at 900 by 620 pixels. It reports
process-start-to-render, address Return to the first real article frame,
Reload, cached Back (navigation callback time and time to the next visible
frame), time to paint a new tab during a held response, and time to draw a
replacement article after cancelling that response. The fixture
holds one TLS response for 1.25 seconds and can tell whether the new request
started before the hold finished. Timings are local loopback with fresh
sessions and bounded resources; they are not public-web or Wikipedia timings.
Pass `--size medium` to use the owned expanded article and much larger CSS
sheet for repeat-visit measurements.
Working set never includes the Python fixture. On Windows the test records
the browser and its own transport child separately, plus their summed resident
and private committed memory. Summed working sets can count shared pages twice.
The transport process is joined and reaped at the end of each run.

## Static article rendering

An owned synthetic article in the engine tests asserts a heading/section outline,
tables, figure geometry and pixels, and link destinations at narrow and wide
viewports. Static infoboxes now reserve cells across rows and columns, stop
spans at their row group, and keep table-row backgrounds below spanning text.
Definitions and figure captions use separate readable blocks. Horizontal
logical CSS margins, padding and size aliases use the authored LTR/RTL
direction and share the ordinary physical-property cascade. Table tracks are
still simplified; neither intrinsic column sizing nor full CSS table layout
is claimed. It uses no Wikipedia content or public network. Common static
adjacent/general sibling relationships, attribute prefix/suffix/substring
queries, and readable superscript/subscript links now have coverage. The CSS candidate index preserves specificity and
document order while avoiding a scan of unrelated rules for every element; the
ignored `measure_article_selector_index` development test measures this stage
alone. The HTML parser also bounds raw allocations during chunked parsing, before
the final visible tree is built, including comments and template nodes.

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
