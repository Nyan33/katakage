# Katakage · 片陰

An independent browser experiment with its own local HTML layout and CPU renderer. Its native shell offers a quiet new tab, a vertical tab rail and named local workspaces. Neither the engine nor the shell uses Chromium, WebKit, Qt or a system WebView.

**Use local, trusted HTML only.** Katakage does not fetch public URLs, execute JavaScript, load extensions, handle accounts or guarantee site/process isolation. Workspace and container labels are local ways to organize tabs, not a way to isolate online identities.

![The Lightwell fixture drawn by Katakage at 900 pixels](docs/field-note-wide.png)

[The same document at 320 pixels](docs/field-note-narrow.png). These two images are engine frames, not a screenshot of the native shell.

Next product milestone: [read a live Wikipedia article](docs/roadmap.md). This is planned, not supported yet.

## Try it

Install Rust with Cargo (the repository pins 1.85.1). Run from the checkout:

```sh
cargo run --manifest-path preview/desktop/Cargo.toml --locked
# Optional: start directly on a trusted local file.
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- fixtures/workbench/index.html
```

Open the workbench, click a link and resize the window. **Ctrl/Cmd+L** focuses the address; **Ctrl/Cmd+T** opens a tab and **Ctrl/Cmd+F** finds rendered text. The new tab can show the logo and bookmarks or a clock and wallpaper. Select **Menu → New tab settings** to change the layout, photo, clock font and time format. [Shell controls, profile boundaries and native test instructions](docs/shell.md).

Open `katakage://tictactoe` for the [built-in offline game](docs/game.md). You play X; the board stays in its own tab.

The separate engine CLI needs no window. Its screenshots and link maps use the same local layout as the desktop:

```sh
cargo fetch --locked
cargo run --locked --offline -- fixtures/workbench/gallery.html --root fixtures --width 830 --height 620 --out gallery-wide.png
cargo run --locked --offline -- fixtures/workbench/gallery.html --root fixtures --width 390 --height 620 --out gallery-narrow.png
cargo run --locked --offline -- fixtures/workbench/records.html --root fixtures --find Sandstone --map hits.tsv --out highlighted.png
```

The optional older raw-frame preview is still useful for pixel regressions: `cargo run --manifest-path preview/Cargo.toml --locked -- fixtures/index.html`.

## What works now

- Owned DOM populated by pinned html5ever; local UTF-8 HTML, structural recovery and entities. No script execution or arbitrary encodings.
- A small CSS cascade with local stylesheets, viewport width, height, orientation and aspect-ratio queries, common selectors, basic fonts/spacing, responsive block/inline, flex and explicit grid tracks, tables and lists. Solid sRGB, HSL and alpha on text, backgrounds and borders render in the CPU backend. Local pages can name these colors with inherited, case-sensitive `--palette` properties and whole-value `var()` fallbacks. Not the full CSS standard.
- CPU glyph and shape painting, limited Unicode shaping and line-level bidi, a [bundled Japanese fixture font](assets/KatakageLocalJapanese.md), local PNG/JPEG/P3/SVG, and visible-text search. SVG nested resource resolution is disabled. Local page metadata supports explicitly declared PNG/SVG icons. Local `picture` / `srcset` sources can follow the CSS viewport and screen density; [the engawa](fixtures/workbench/picture.html) demonstrates a close crop on narrow windows. Only files within the selected document folder are loaded.
- Bounded document-relative local paths, fragments, click rectangles, per-link keyboard focus geometry, Back/Forward/Reload and per-document resource caching. No service workers, cookies, account storage or browser network layer.
- Slint + Winit presentation. The shell's renderer displays engine pixels; the engine does not delegate layout to Slint. [Font attribution](assets/FONT-LICENSE.txt) and native UI test scope are separate.

## Verify the build

```sh
cargo test --locked --offline
cargo build --locked --offline
python3 tools/check_frames.py target/debug/katakage
python3 tools/check_workbench.py target/debug/katakage
cargo test --manifest-path preview/desktop/Cargo.toml --locked
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- --smoke out/shell
```

Use `python` and `target/debug/katakage.exe` on Windows. The workflow builds the core and Slint desktop and runs tests on Linux, Windows and macOS. A Linux step uses a private X11 display for OS-level test input. Independent Windows and macOS jobs prove that a real compositor surface launches and resizes, using only application-local simulated input. Offscreen software tests on other systems are not native desktop acceptance; see [validation](docs/validation.md).
