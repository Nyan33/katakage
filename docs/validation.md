# Validation: local prototype, not public-web readiness

This project has two runnable entry points backed by the same layout: a command-line image tool and a native Slint desktop. The old framebuffer preview remains useful for an independent pixel comparison.

| Check | What it establishes |
| --- | --- |
| `cargo test --locked --offline` | Local parser recovery, CSS cascade, wrapping, flex/grid/tables/lists, image decoding/scope, font shaping, fragments/history, explicit icon boundaries and keyboard-link rectangles. |
| `python3 tools/check_frames.py target/debug/katakage` | Decode the CLI's actual PNGs, compare pixels with its PPMs, verify canvas colors and confirm the same first fixture reflows at both widths. |
| `python3 tools/check_workbench.py target/debug/katakage` | Run the actual local CLI through links, responsive layouts, tables, find highlights and Unicode case folding. |
| `cargo test --locked --offline --test fonts` | Authored `font-family` chooses bundled sans/serif/mono, `font-weight` selects genuine faces, Japanese fallback remains usable, and search/selection use the same shaped geometry. No web fonts. |
| `cargo test --locked --offline --test scroll_blit` | Compares retained scroll strips byte-for-byte against a fresh frame across scales and mixed transparent/image/text scenes; fresh frames replace cached ones when layout/phase changes or overlays dirty the cache. |
| Desktop `--smoke` and `--document-smoke` | Actual Slint component, offscreen renderer, text input and application callbacks. A temporary isolated *test profile* and fixture directory are used. This is not OS mouse/keyboard injection. |
| Desktop `--dpi-smoke` | Dispatch 100%, 125% and 150% toolkit scale on the same logical article; verify physical backing dimensions, focus and the same page link through the real compiled component. This is not a multi-monitor test. |
| Desktop `--selection-smoke` and `--disclosure-smoke` | Select real document text across links, copy by Ctrl/Cmd+C, and exercise nested scriptless disclosures by click and Tab/Enter; controls keep focus and hidden content is not searched. |
| Desktop `--tab-smoke` | Open a trusted local link in a background tab with middle-click, switch tabs, close and reopen in the same workspace with its identity, history and container intact. |
| Desktop `--address-smoke` | Actual address/Classic input suggests known local pages. Keyboard and pointer choose results; there is no remote search, unrelated filesystem enumeration or cross-container suggestion history. |
| Desktop `--chooser-smoke` | Synthetic article chooser callback with a generated file and a real Japanese ASCII-mixed address pixel regression. This does not open the operating system file chooser. |
| Desktop `--visual-audit` | Actual rendered 1440×900 Classic/Minimal/settings and 390px settings captures. Generated clock time and profile are fixed only for the test. The private approved reference is optional and not bundled. |
| Linux native X11 harness | Isolated native window, mouse click, Back, initial address keyboard entry, Ctrl+T and resize. Requires a private X server; a sandbox without Unix socket support cannot establish this result locally. |
| Windows native chooser | UI Automation is limited to the exact dialog of the test app's process and selects only a generated fixture. The app produces its own receipt and surface image. No global keyboard hook, clipboard read or desktop screenshot. |
| Windows/macOS native-surface job | Opens a real Winit window, verifies physical surface dimensions and saves own-window frames. Sends events only inside that application. Real platform launch and resize, not OS-level input or physical devices. Failed/missing is not a pass. |

[First native shell CI run on the three operating systems](https://github.com/Nyan33/katakage/actions/runs/50253605625) passed its Linux, Windows and macOS matrix. Linux got the native X11 harness. Windows and macOS compiled, tested and ran the software smoke path, not a physical desktop interaction. [A later native Winit run](https://github.com/Nyan33/katakage/actions/runs/50260245295) also verified the Windows and macOS compositor, own-window captures and app-local navigation after actual size notifications. It did not use physical HID, accessibility or native file-picker tests. [Latest checks on develop](https://github.com/Nyan33/katakage/actions?query=branch%3Adevelop) show the status of newer trees; an old green run does not certify a later branch tip.

`cargo run --release --example bench_local --locked --offline -- 90` samples the single-process local document open, reflow and CPU surface path with a warm OS file cache. This does not measure OS cold startup, first native paint, FPS, account isolation, IME or the performance of other browsers.

To render the authored type specimen, run `cargo run --locked --offline -- fixtures/workbench/author-fonts.html --width 700 --height 434 --out article.png`. On a narrow viewport the genuine face can change where text wraps. The default unstyled text uses the same regular sans fallback. [Face provenance and hashes](../assets/DejaVu-page-fonts.md).

Local heading, link and choice names resolve bounded same-document `aria-labelledby` references, before an explicit `aria-label` or displayed text. This is a portion of the [Accessible Name computation](https://www.w3.org/TR/accname-1.2/#computation-steps), not a full browser accessibility tree, full CSS visibility analysis, or a screen-reader test.

No public URL navigation, JavaScript, sandbox, real credentials or extension APIs are enabled. Do not equate any test result here with open-web compatibility or security.

The local reading exercise at `fixtures/workbench/reading.html` changes the root font size on narrow windows. Font size supports px, %, em and rem. Percentage/em line heights compute from the final font size before inheritance; numerical line height remains relative for children. Bold and code markup have built-in faces which authored CSS may override. The new-tab interface keeps its own UI typography.

For a CPU-only text reflow probe, run `cargo run --release --example bench_flow --locked --offline -- 60 mixed`, then replace `mixed` with `unique` or `default`. The inputs alternate 390/900 px widths: the mixed article repeats styled and Japanese phrases; the second changes the words in every row; the third uses default ASCII. The probe does not time startup, native presentation, network or end-user FPS. Shaped word widths are reused within only one layout and only up to the defined bounds. The measured advance also travels with the actual line item, so bidirectional placement and link bounds use the same value.

Windows native field acceptance is independent from the open-file dialog and the desktop software smoke. A separate process edits this test window's named address through UI Automation's ValuePattern, reads the Unicode draft back, and invokes a proposed local page. The application separately checks the actual file, rendered body and same-tab navigation. This is a platform accessibility integration test, not a physical keyboard, IME or screen-reader assessment.

Local CSS palette acceptance uses the authored reading fixture. Case-sensitive names, alias computation before inheritance, invalid cycles (including references in fallbacks), per-element overrides, `!important`, and viewport changes are checked against actual engine drawing operations. Only whole-value `var()` in color, background-color and border-color is promised. No CSS registration API, gradients or arbitrary property substitution.

`katakage-desktop --scroll-smoke OUT` drives the ordinary document wheel, inspects the actual desktop image and compares it byte-for-byte to a complete independent render. Overlapping rows are reusable only at an unchanged device-pixel phase. A highlight, selected text, focused target, page change, changed DPI or excessively large frame cannot leave stale pixels. At most one clean frame of up to 8 MiB per window is retained. The renderer still copies the output into the UI image; this is not GPU compositing or an FPS claim.

The local art-direction fixture `fixtures/workbench/picture.html` changes the framing at 440 logical px. In the narrow layout the denser source keeps the same CSS size. `cargo test --locked --offline --test responsive_images` checks source order, media and MIME conditions, fallbacks and fixed/vw source sizes. Desktop `--dpi-smoke` checks the actual displayed swatch changes with backing density while its hit/layout coordinates do not.
