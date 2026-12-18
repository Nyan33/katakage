# The native Katakage shell

Run from the repository root:

```sh
cargo run --manifest-path preview/desktop/Cargo.toml --locked
# Or start on a specific local HTML document instead of a new tab:
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- fixtures/index.html
```

This is an experimental **local document browser**, not a safe browser for public websites or real accounts. Open *Menu → Open fixture index* or type `index.html` in the focused address field. Page pixels, links and navigation are produced by Katakage’s own Rust core. Slint 1.13.1 (compatible with the repository’s Rust 1.85.1 pin) and Winit supply the desktop controls and software window, without Qt or a WebView. The old `preview/Cargo.toml` framebuffer viewer remains unchanged for engine pixel regression tests. Slint’s attribution widget lives under *Menu → About Katakage*.

## First interactive slice

- Create and close tabs, move through a tab’s history, or find a tab in the current workspace. Shortcuts include **Ctrl/Cmd+T**, **Ctrl/Cmd+W**, **Ctrl/Cmd+L**, **Ctrl/Cmd+K**, **Ctrl/Cmd+D**, and **Alt+Left/Right**. The first typed character on a new tab goes into the actual address editor.
- The sidebar can be wide or a square-tile rail. Clicking the lower puzzle marks the extension inventory honestly as empty. No status light claims a tab is playing audio. Native window decorations remain native.
- Workspace switching selects a different collection of tabs; it does not change any tab’s container. The container menu opens the same local address in another tab without overwriting history. Real cookies, authentication, extension execution and account isolation are not implemented.
- Classic displays the chosen Katakage wordmark, a local address/search field and bookmarked pages. Minimal shows a clock and time-sensitive greeting over the project’s original West Wall wallpaper. This first slice keeps changes within the process; persistence, local photos, font controls, and locale checks are separate gates, not silently implied.

## Verify what runs

```sh
cargo test --manifest-path preview/desktop/Cargo.toml --locked
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- --smoke out/shell
```

`--smoke` uses the real compiled Slint component, software renderer, event dispatcher, text input and application callbacks. It writes deterministic-layout PNGs and exercises early text entry, real engine link hit testing, Back, Ctrl+T, the footer menu and a narrow window. It does **not** drive the OS or prove accessibility, Wayland/macOS/Windows input, or IME compatibility. To exercise native Linux input in CI, use `python3 preview/desktop/tests/native_x11.py /absolute/path/to/katakage-desktop /usr/bin/Xvfb [frames-directory]` on an isolated Linux runner with X11, XTest, xauth, Pillow and fonts. It starts its own authenticated, TCP-disabled display. For Linux with a WOFF-only default sans-serif family that the pinned renderer cannot read, run the smoke test with a Fontconfig fixture mapping `sans-serif` to an installed TrueType font (e.g. DejaVu Sans). This does not require changing system fonts.
