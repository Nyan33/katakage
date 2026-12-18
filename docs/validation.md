# First local-document engine milestone

| Procedure | Evidence |
| --- | --- |
| Linux Rust 1.85.1, Cargo locked/offline | Core compiled; all 13 unit and integration tests passed. No third-party crates in the core. |
| CLI rendering of `fixtures/index.html` | 900×620: document height 512 px; 320×620: 565 px. Both yielded 50 paint operations; the arrangement, not the content, changed. |
| Pixel check | PNG CRC and zlib stream checked; decoded RGB identical to PPM at both widths. Header and canvas used the expected stylesheet colors. |
| Navigation state | Hit rectangle leads to the second local file; backward and forward restore the expected page. A missing file leaves the current page unchanged. |
| Native preview | Rust binary built on Linux x86_64. This VM denies creating a Unix display socket (`EPERM`); the X11 runner could not start a screen. No claim of an interactive pass on this VM. |
| Other operating systems | Cross-target `cargo check --all-targets` passed for the core on x86_64-pc-windows-msvc and aarch64-apple-darwin (type checks only). Native Windows/macOS build and core checks are configured in CI. No native results are claimed from the Linux development VM. |
| Full web engine | Not claimed. No networking, JS, sandbox, user sign-in, extensions, performance benchmark or compatibility certification. |

The separate X11 acceptance harness launches a private Xvfb, opens the real window, compares its visible framebuffer against independently emitted PNGs, injects a link click and checks Backspace. A green run in a capable environment is still required. Widget code does not stand in for system-level verification.

