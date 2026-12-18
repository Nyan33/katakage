# Katakage · 片陰

An independent browser engine, starting with a small local-document renderer in Rust. Open the field note, resize the window, and follow its link: Katakage parses the markup, resolves styles, breaks lines, paints the picture and maps the click to a second document. Neither Chromium, WebKit, Qt nor a system WebView is involved.

**This is an early prototype for trusted fixtures, not a browser for the public web.** It does not open URLs, run scripts, load extensions or store accounts. The native desktop preview is experimental. It opens local documents; it is not the finished Katakage interface.

![The Lightwell fixture drawn by Katakage at 900 pixels](docs/field-note-wide.png)

[See the same page reflowed at 320 pixels.](docs/field-note-narrow.png) These are frames from the engine, not mockups or desktop screenshots.

## Run

Install Rust with Cargo (pinned toolchain: 1.85.1). From the root of the checkout:

```sh
# Open the first local desktop shell. The first build fetches pinned packages.
cargo run --manifest-path preview/desktop/Cargo.toml --locked

# Or open an engine-only framebuffer window.
cargo run --manifest-path preview/Cargo.toml --locked -- fixtures/index.html

# Render without a window. Fetch pinned source once before offline builds.
cargo fetch --locked
cargo run --offline --locked -- fixtures/index.html --width 900 --height 620 --out frame.png
cargo run --offline --locked -- fixtures/index.html --width 320 --height 620 --out narrow.png
```

In the desktop shell, type `index.html` to open the field note. See [desktop controls and checks](docs/shell.md). In the engine-only viewer, click **Read the field study**, press **Backspace** to return, or resize the window. Tab/Enter focuses and opens a link, Alt+Left/Right navigates history, Page Up/Down or the wheel scrolls, F5 reloads, Esc exits. Pass a different local HTML file on the same command line to try your own fixture. Only relative documents and resources below its directory are opened.

For the headless tool, use `--height` and `--scroll` for slices of a document, and `--map links.tsv` for document-relative link rectangles. A `.ppm` output gives raw RGB; PNG uses stored DEFLATE blocks and is intentionally larger.

Linux preview: X11 or XWayland (the X11 client libraries are required). The Rust window crate has Windows/macOS backends. Linux compilation and the headless flow have been checked; native Windows/macOS and live window input need their own successful runs. The CI definition is not a test result.

## What is ours?

| Stage | Implemented | Not implemented |
| --- | --- | --- |
| DOM | Owned DOM from the pinned html5ever static parser: proper document scaffolding, entity decoding, character normalization and tree recovery | Scripting, document encodings besides UTF-8, browser quirks rendering, SVG/MathML |
| CSS | Embedded styles, inline style, local sheets, simple/compound selectors with descendant and child relations, width media queries, specificity, source order, `!important`, basic inheritance | Combinators, pseudo-classes, style sheets over the network, full CSSOM |
| Layout | Block and inline flow, word wrapping and long-word breaks, typed width/min/max, directional padding and margins, shared line baselines, aspect-preserving image sizing | Flex/grid, floats, margin collapsing, complete inline formatting |
| Paint | CPU display list, clipped RGB fills, sampled glyph masks, text underlines, nearest-neighbour PNG/P3 input with alpha blending, PNG/PPM output | General image codecs, video, GPU, full Unicode shaping |
| Session | Hit testing, local links and block fragments, back/forward/reload, per-document relative references | Origins, storage isolation, permissions, tabs/containers, sandbox, extensions |

The fixed grayscale font atlas is derived from DejaVu Sans. Display text currently covers printable ASCII (unsupported characters show a fallback glyph); the parser itself keeps UTF-8. [Font attribution and permission](assets/FONT-LICENSE.txt). The included arcade illustration is original procedural art, reproducible with `python3 tools/make_fixture.py`.

The core crate is platform-neutral. The small Rust `preview/` uses minifb only to present pixels and receive input; it neither interprets HTML nor lays out text. This keeps the framebuffer contract testable independently of the final browser shell. Native shell design, advanced typography, web compatibility and security review are separate milestones.

## Check

```sh
cargo fetch --locked
cargo test --locked --offline
cargo build --locked --offline
python3 tools/check_frames.py target/debug/katakage
cargo build --manifest-path preview/Cargo.toml --locked
```

On Windows use `python` and `target/debug/katakage.exe`. The frame check independently decodes PNG with Python's standard library, compares every pixel against raw PPM, checks canvas colors and validates reflow at both sizes.

For interactive Linux regression, run the following in a normal environment that permits **private Unix sockets**; it owns a dedicated Xvfb screen, never a personal desktop:

```sh
python3 tools/check_window_x11.py preview/target/debug/katakage-preview target/debug/katakage /usr/bin/Xvfb
```

It checks real X11 resize, presentation, click and Backspace, requiring Xvfb, xauth, xwininfo, libXtst and Pillow with XCB. [Validation status and boundaries](docs/validation.md).

