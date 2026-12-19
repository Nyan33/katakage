# Next product milestone: read Wikipedia
**After the current controlled work.** This is a target, not a feature of this checkout. The ordinary browser opens trusted local documents. Its separate HTTPS lab is restricted to an explicitly configured local test origin.

A tester must be able to paste a real HTTPS Wikipedia article URL into the ordinary address bar, read its live article text and see at least one illustration in Katakage's own rendering engine, follow an internal article link, and use **Back** to return to the original article. Record the two URLs, build revision and displayed result. A bundled copy, mirror, screenshot, mock server, system WebView or hand-picked offline demo does not meet the milestone.

Before testing the live site, build and test a minimal read-only HTTPS transport using a maintained library, without bypassing certificate checks. Keep remote documents physically and logically separate from local file permissions, profile files and privileged internal routes. Validate scheme and allowed origins on every hop and bound redirects, sizes and timeouts. Wikipedia article media can use a separate Wikimedia origin: explicitly scope image reads to the selected article and approved media origin; do not broaden document navigation or share local authority. Surface errors honestly when a page or image cannot be loaded.

No credentials, account/session integration, JavaScript, extensions, arbitrary downloads, background crawling or general-purpose browsing are required for this first milestone. Passing transport/isolation tests or rendering a local fixture is preparation, not completion.

## Later: YouTube

A later milestone would exercise live video playback and requires separate work on JavaScript, media APIs, rendering compatibility and sandbox boundaries. It is not part of the static reading milestone, and a working Wikipedia article would not imply it is supported.
