# The native Katakage shell

Run from the repository root:

```sh
cargo run --manifest-path preview/desktop/Cargo.toml --locked
# Or start on a specific local HTML document instead of a new tab:
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- fixtures/index.html
```

This is an experimental **local document browser**, not a safe browser for public websites or real accounts. Open *Menu → Open fixture index* or type `index.html` in the focused address field. Page pixels, links and navigation are produced by Katakage’s own Rust core. Slint 1.13.1 (compatible with the repository’s Rust 1.85.1 pin) and Winit supply the desktop controls and software window, without Qt or a WebView. The old `preview/Cargo.toml` framebuffer viewer remains unchanged for engine pixel regression tests. Slint’s attribution widget lives under *Menu → About Katakage*.

## Desktop controls

- Create and close tabs, move through a tab’s history, or find a tab in the current workspace. Shortcuts include **Ctrl/Cmd+T**, **Ctrl/Cmd+W**, **Ctrl/Cmd+L**, **Ctrl/Cmd+K**, **Ctrl/Cmd+D**, and **Alt+Left/Right**. **Ctrl/Cmd+F** searches laid-out text in the displayed local document; Enter / Shift+Enter or F3 / Shift+F3 cycle highlighted results, and Escape closes the bar. Searches are not saved. Use **Ctrl/Cmd+Tab** and **Ctrl/Cmd+Shift+Tab** to cycle tabs within the current workspace. The first typed character on a new tab goes into the actual address editor. Normal local paths, percent-encoded names and document fragment links use the same bounds-checked resolver as the engine. Scroll position is retained per history entry.
- The sidebar can be wide or a square-tile rail. Right-click a tab (or press Shift+F10 for the active tab) to pin or unpin it. Pins are first in their own workspace, retain their session identity when moved, and survive restart. Right-clicking a background tab never activates it. Local documents with an explicit, in-scope PNG or SVG icon show it on the tab and Classic shortcut. Recently opened icons are kept in a bounded in-memory cache, never fetched remotely. A document without an icon receives a stable initial and a muted, contrasting background; a nearby address fragment does not change it. Clicking the lower puzzle marks the extension inventory honestly as empty. No status light claims a tab is playing audio. Native window decorations remain native.
- Workspace switching selects a different collection of tabs; it does not change any tab’s container. The container menu opens the same local address in another tab without overwriting history and lets you name a new local container. **Menu → Move tab to workspace** keeps the tab its exact history, scroll and container. Real cookies, authentication, extension execution and account isolation are not implemented.
- Classic displays the chosen Katakage wordmark, a local address/search field and bookmarked pages. Minimal shows a clock and time-sensitive greeting over the project’s original West Wall wallpaper. Open **Menu → New tab settings** for eight clock faces, system/12h/24h time and local wallpaper. Round exposes genuine font weight and width; Handwritten supports weight and Editorial has two real weights. Changing the live clock never steals the address editor’s focus.

## Your desktop profile

Layout, clock, the sidebar, bookmarks, tabs, histories and workspace membership are saved to a versioned local profile. Sessions are separate for each document root. Pass `--profile DIR` to use a disposable profile. Launching the installed binary outside the source checkout still provides a small built-in local fixture, including `workbench/index.html`. If a page in a restored tab is no longer available, the tab shows an explicit missing-file state rather than another tab’s content. No account data, site cookies or third-party tracking is involved.

**Choose photo…** opens the platform’s local file chooser; Linux needs a working desktop portal. A worker checks PNG/JPEG and size limits (32 MiB/24 MP), applies orientation, downsizes and saves only a metadata-free RGB JPEG under the profile. Reset clears that owned copy, never the chosen source. The photo is shared by Classic and Minimal. The shell selects dark or light glyphs for the actual centered, cropped area under the clock; mixed photos receive a localized feathered backing rather than darkening the whole picture.

System time uses the OS user time preference on Windows/macOS, the GNOME clock preference where present, or the Linux time locale. 12-hour and 24-hour overrides are always available. Native mixed-DPI/IME, screen-reader use, macOS/Windows desktop behavior and host file-picking need dedicated acceptance on their respective platforms; the offscreen smoke run does not prove these.

## Verify what runs

```sh
cargo test --manifest-path preview/desktop/Cargo.toml --locked
cargo run --manifest-path preview/desktop/Cargo.toml --locked -- --smoke out/shell
```

`--smoke` uses the real compiled Slint component, software renderer, event dispatcher, text input and application callbacks. It writes PNGs from the actual executable and exercises early address typing during a real asynchronous photo decode, a renderer link, Back, Ctrl+T, mouse-operated clock settings/width/12h, photo reset, profile restoration, and a narrow window. It supplies a generated temporary photo directly at the native picker’s path boundary; it does not automate the OS file chooser. It does **not** drive the OS or prove accessibility, Wayland/macOS/Windows input, or IME compatibility. To exercise native Linux input in CI, use `python3 preview/desktop/tests/native_x11.py /absolute/path/to/katakage-desktop /usr/bin/Xvfb [frames-directory]` on an isolated Linux runner with X11, XTest, xauth, Pillow and fonts. It starts its own authenticated, TCP-disabled display. For Linux with a WOFF-only default sans-serif family that the pinned renderer cannot read, run the smoke test with a Fontconfig fixture mapping `sans-serif` to an installed TrueType font (e.g. DejaVu Sans). This does not require changing system fonts.

### Checking against the approved design

`cargo run --manifest-path preview/desktop/Cargo.toml --locked -- --visual-audit out/design` captures **the executable**, not the design source: Classic, Minimal, default/custom wallpaper settings at 1440×900, plus a narrow 390×520 modal. It runs with a disposable profile, local fixture bookmarks and a fixed 23:42 clock so those frames can be compared at the same scale. The normal clock always reads local time.

Keep the desktop settings as a **centered modal**, not a sidebar. In either layout the order is **Layout → Wallpaper → Clock font → Time format**. The first two stay visible at small sizes. An imported photo can be reset directly in the Wallpaper row; Reset is disabled for the default built-in art. The row of four typefaces reduces to two columns on narrow displays, where the scroller keeps the last time control reachable. The Classic gear and the sidebar menu open the same settings. The expanded sidebar uses real fixture titles; neither a mock remote service nor an invented playing-audio dot belongs in the build. OS title-bar decorations are not drawn a second time.

With the three approved v2 reference PNGs available, `python3 preview/desktop/tools/compare_approved.py APPROVED_DIR out/design out/comparison` checks the settings reference’s SHA, validates the four labeled regions on both default and imported wallpaper using Tesseract, and generates a side-by-side contact sheet for human review. On the narrow test the same executable scrolls to the bottom and changes the time format with pointer input.


`cargo run --manifest-path preview/desktop/Cargo.toml --locked -- --document-smoke out/document` checks find, scrolling between two occurrences, switching between tabs, moving one temporary file away, and recovering the same tab by restoring the file and reloading. The originals in your filesystem are never used.


On a local document, Tab and Shift+Tab traverse actual visible anchors in reading order. A wrapped link is one focus stop, whereas two separate links to the same destination stay distinct. Enter follows the selected link through the local engine, the focus ring follows it across viewport changes, and the final Tab can leave the document rather than trapping the keyboard. Page Up/Down, arrows and Space scroll while document content has focus. This is keyboard navigation, not a finished screen-reader representation of arbitrary pages.

### Real native window, separately from headless rendering

Run `python3 preview/desktop/tests/native_surface.py /absolute/path/to/katakage-desktop out/native` on a dedicated Linux, Windows or macOS desktop/GUI CI runner (use the `.exe` path on Windows). This launches exactly the normal Slint/Winit CPU backend and creates an actual OS window using only a disposable local profile. It verifies initial focus, visible content, Back and tab navigation, two sizes and three distinct application-surface PNGs. The capture is restricted to that window; it never screenshots the desktop or types into other apps. The check fails without a window server rather than falling back to an offscreen success. Even a passing run confirms app-local input dispatch on that OS, not physical HID, OS-level accessibility, Wayland gestures or a file-picker review.

### Display scale
The local article's layout, scroll, link hit testing and search stay in logical pixels; its raster, outline, find marker, rounded frame masks and variable clock follow the display scale. The CPU article surface keeps both physical sides within 4096 pixels. To verify the scale-change path without a specific monitor, run `katakage-desktop --dpi-smoke out/dpi`. It dispatches the toolkit's real scale-change event at 100%, 125% and 150%, clicks the same logical article link at each size and writes actual rendered frames. This does not substitute for moving a native window between real mixed-DPI displays.

### Select and copy a local passage
Drag in the article to select text, including across wrapped links or paragraphs. A click still follows its link; moving four logical pixels starts a selection rather than navigation. Ctrl+C (Cmd+C on macOS) copies the chosen plain text while the article is focused. Ctrl+A (Cmd+A on macOS) selects the entire laid-out document, including text below the viewport, without copying it. In the address field the same shortcut selects only the draft address. Escape clears the article selection. Selection is local, ephemeral and not restored after reflow or navigation. ASCII caret positions use exact character advances. Shaped text follows glyph-cluster boundaries, so Japanese ideographs can be selected individually without splitting a ligature or combining sequence. A non-interactive regression runs the ordinary component and input dispatch via `katakage-desktop --selection-smoke out/selection` with its own in-memory clipboard; it does not inspect the system clipboard.

The selection smoke also asserts the original UTF-8 bytes survive copying Japanese text. The licensed bundled Japanese subset now draws these three characters in the actual desktop article. Additional characters depend on installed font coverage; do not infer full CJK or full IME coverage from this example.

### Local HTML disclosure controls
Click the summary of a local `<details>` element to open it. Tab and Shift+Tab traverse real links and visible summaries in document order; Enter activates either, while Space only activates a focused summary and otherwise scrolls. A click makes that summary the keyboard target. Hidden descendants are neither tab stops nor find results. The bundled interactive example is `workbench/disclosure.html`; test via `katakage-desktop --disclosure-smoke out/disclosure`.

While this process is open, a tab remembers which nested disclosures it toggled in up to 64 recently used local documents. Another tab, even for the same file, starts independently. A real Reload and changed file contents discard those overrides; closing the app never writes them to disk. The page now receives both logical viewport dimensions, so supported vertical CSS and height media queries respond to a height-only window resize.

### Browser tab shortcuts
Middle-click a link in a local page to open it in a background tab in the current workspace and container. An invalid or unsupported link leaves no empty tab. Ctrl/Cmd+Shift+T or **Menu → Reopen closed tab** returns the most recently closed tab in this workspace, with its same ID, container, pin, location history and scroll positions. The list is limited to 20 across the process; it is not saved across restarts. `--tab-smoke DIR` drives these gestures on a private pair of articles.

### Search in the address bar or on Classic
Typing a title or a filename offers up to six local pages. The normal profile knows the bundled examples (try **Letterforms**); otherwise results use already opened tabs and recent visits from the current workspace **and** container. A saved bookmark title is suggested only when the page is already in that scope. There is no remote completion service and no directory scan. Arrows select a row, Enter or a click opens it, and Escape dismisses the dropdown without changing what you typed. Explicit file paths keep their exact meaning. Try `katakage-desktop --address-smoke out/address` for actual input and screenshots on both layouts.

### Choose a local HTML document
Press Ctrl/Cmd+O or choose **Menu → Open local document…**. The OS file dialog starts in the active document’s directory and accepts regular HTML/HTM files in the *existing* rooted local workspace. Choosing another folder does not expand the workspace. A cancel leaves the current page alone; if the tab or location changed while the dialog was open, its result is not applied. The production dialog is parented to the actual Slint/Winit window. `--chooser-smoke DIR` drives the native component shortcut/response route with an injected picker, so CI can verify cancellation and identity without touching a person's actual desktop; that command itself does not test the OS dialog.

The editable address can show mixed Japanese/ASCII local paths with the same small licensed Noto-derived face as the core. The visible address smoke compares the pixels of distinct kanji, not merely the stored path. The included Japanese subset is limited; this does not establish full system IME or complete CJK coverage.

On a Windows desktop-capable runner, run `powershell -NoProfile -File preview/desktop/tests/native_chooser_windows.ps1 -Binary PATH_TO_KATAKAGE_EXE -Out FRESH_OUTPUT_DIR`. The app uses its normal system chooser in a disposable local workspace. The driver locates the common dialog by its own child's thread, process ID and native window, selects the uniquely named fixture and activates that row (or the verified Open button); a positively identified standard filename field is a fallback. The app must independently report the exact canonical document, URL, title and rendered body before saving its own-window screenshot. A failing run logs only state flags and error categories, never a list of files or an absolute path. It neither types global keys nor captures the desktop. An unavailable dialog is a failed test, not an offscreen success.

### Reading the chrome and preview images
The desktop chrome has its own English UI typeface (Inter). A local document uses the engine's article typefaces and a document icon is supplied by its local HTML. These are unrelated to the approved fennec identity. On Classic the fennec has a wordmark; Minimal intentionally shows only the clock and a greeting over the wallpaper. The fennec still identifies a new tab in the rail.
- The sidebar's puzzle opens the extension information, not an actual extension runtime. Its ellipsis opens the application menu. Workspace layers with a small chevron switch the group of tabs.
- Tabs show an authored local favicon where supported, otherwise a coloured title initial. There is no fake audio badge; the renderer has no media playback state. Pinning is a separate state: the same original pin drawing sits *inside* the same 36×36 tile when collapsed, and the 100%/125% audit checks that it remains visible. No extra raspberry dot appears.
- Reload and Bookmark are present but inactive on New Tab. Forward is omitted on very narrow windows. The OS supplies native decorations; an offscreen client-area capture cannot verify those decorations.
- On expanded tabs Close is drawn for the active tab, hover or keyboard focus rather than cluttering every inactive tab.

### Later: standalone site windows
A website should be installable as a named app even if it supplies no manifest. A future Apps view will manage its title, icon and dedicated minimal window. Launching it must not silently switch identity: retain the original container to reuse its session, or explicitly create an isolated container. A workspace groups windows and tabs; it does not isolate a site's data. This is a design requirement, not a feature of the local preview. Public-site installations, accounts and session reuse remain unavailable until the network and storage boundaries are independently qualified.

### Local document interactions and accessibility

Middle-click or Ctrl/Cmd-click opens a local link in a background tab with the same workspace and container. Ctrl/Cmd+Enter does the same for a focused link. Ordinary clicks stay in the current tab. On a focused named radio button, arrow keys select and focus the previous or next enabled, laid-out option in that same form group; either end wraps. Local checkbox and radio controls accept label clicks and Tab/Space; they retain their in-memory state when switching tabs, restore document defaults on reload, and never submit any data.

The native accessibility build enables Slint/Winit's AccessKit backend. The document exposes its visible headings as named text with a heading-level description and links as named actionable buttons. They are not native HTML heading/link roles or a complete web accessibility tree. `--semantic-smoke` exercises the component; `tests/native_accessibility_windows.ps1` separately requires the operating system UI Automation provider to locate and invoke actual shell controls. A passing component test is not a screen-reader or physical IME test.

The ordinary Ctrl+O component smoke selects an authored local article, paints it, changes only the font family in its disposable fixture, and verifies a changed render after F5. It does not change the default UI or clock font.

### Choose a local project folder

Menu → **Open local folder…** selects one folder with the platform's folder chooser. A new folder starts on a focused, blank tab; no index file is required, and the folder is not scanned. Ctrl/Cmd+O opens HTML only *inside* the currently selected folder. Selecting another folder never grants that document command access to both. Returning explicitly to a previously selected folder restores only its own bookmarks and tabs, with a blank tab in front; appearance and clock preferences are shared. Cancel or an invalid selection leaves the current session alone. A restart does not grant access to another stored folder just because it appears in the profile.

For the real Windows folder picker, run `powershell -NoProfile -File preview/desktop/tests/native_folder_windows.ps1 -Binary PATH_TO_KATAKAGE_EXE -Out FRESH_OUTPUT_DIR`. It selects the unique disposable directory in the application's own native dialog (not by typing any path or using global input). The independent application receipt must show a blank, newly scoped tab without an earlier bookmark. Entering the same filename must then paint the *new* directory’s document. The test uses only temporary folders and is not evidence that other desktop platforms have passed.


Visible named local checkboxes expose checked/enabled state. Radio options show selection and group exclusivity through an actionable item with an explicit description; Slint 1.13 does not expose a native radio role. Disabled and hidden controls cannot be invoked through the bridge. Actions are scoped to the current document generation and viewport.

Find in page compares visible grapheme text using simple lowercase and canonical Unicode normalization. For example, typing a decomposed accent finds the original `Café`, and Japanese `か` plus a combining dakuten finds `が`. Search does not remove accents, translate, or modify the source document; copied characters retain their original spelling. This is not a full language-specific case-folding or IME implementation.

### Save as local app (Windows preview)

Windows builds include this local-only feature. On other desktop platforms it remains opt-in (`--features qa-local-apps`) pending native window checks. Open a trusted HTML document and choose **Menu → Local apps → Save as local app…**. Give it a name, choose **Separate app space** (default) or **Current container**, then **Save app → Open app**. The first choice gives the app its own local context; the second retains the named local container. Neither transfers online identities. A saved registration never grants access to a folder by itself.

An app opens in a separate native window without a tab strip or address bar. Its icon comes from the page, or a local initial if no icon was declared. Links, page search and navigation stay inside the explicitly selected folder. Selecting another folder closes its app windows; returning to the original folder restores its registrations. Removing an app unregisters it without deleting HTML. A missing page or a failed profile save is an error, not a successful installation.

Saving a local app does not install a system shortcut, access public websites, run manifest/service-worker hooks or share account cookies. To exercise the compiled UI and both independent software windows, use `katakage-desktop --apps-smoke OUT`. An offscreen smoke test is not a native OS interoperability result. For a **separate native** check on a machine with a working desktop, run `python3 preview/desktop/tests/native_surface.py BINARY OUTPUT --local-apps`: it requires distinct OS handles, independently sized and painted windows, in-app-only navigation and child-only close. It never substitutes the offscreen backend or reads unrelated windows. The options declare checks, not a pass on any OS where that command has not yet run.


### Zoom a local reading tab

Use **Menu → Page zoom** or **Ctrl/Cmd +**, **−** and **0** to enlarge, reduce or reset the current document. Available levels are 75, 90, 100, 110, 125, 150, 175 and 200 percent. The document lays itself out again at the new reading width; the tab strip and toolbar keep the same size. Links and accessibility targets follow the document. Zoom applies just to this tab for its lifetime, not other tabs, system scaling or saved website preferences.

Double-click a word in the document to highlight its original text. A split inline style does not break the word; whitespace outside text does not select a neighbouring line. Only an explicit Copy writes the selected text to the clipboard. The engine uses Unicode word boundaries, not a language-specific dictionary.

When the document has focus, Home/End (or Ctrl+Home/End) goes to the first/last part of that page. In the address or Find field, those keys continue to edit the text instead. Hold Shift to leave selection commands to the text control.

Tab enters each named radio group once. It lands on the selected enabled option. For a group with no visible selection, Tab enters on its first enabled option and Shift+Tab on its last. Use arrow keys to select another option; Tab then moves on to the next control or link. Disabled and hidden options are skipped.

### Tic-tac-toe

Enter **katakage://tictactoe** in the address bar. You play X; Katakage plays O using an optimal move search. Click a square or use the arrow keys and **Enter** or **Space**. **New game** clears the current board. Each tab keeps its own round while open, including when you use Back and Forward. Moves are not written to your profile, and the game cannot be installed or bookmarked as a local page.

The game also opens if you type an ordinary public HTTP or HTTPS address into the browser's address bar while your operating system definitively reports that the machine is offline. The **Opened offline** note describes how the game tab was entered. Katakage does not try the address, send a probe, or save the failed address. An unsupported site, captive portal, ambiguous network, local file error, search field or local document link is not an offline trigger. The direct game address works regardless of connectivity. This remains a local-document preview, not a public-site browser.

Run `--game-smoke OUT` to exercise the generated browser under a software window. `--offline-game-smoke OUT [--require-offline]` uses the real passive OS signal, refuses to fabricate an offline result, and does not request the entered URL.
