# Upstream pins

Matty pins its UI stack exactly. These versions move together: gpuicn is
built and tested against one GPUI Kit release, which in turn pins one
GPUI release. **Recheck before each milestone and never upgrade
silently**: a pin change is its own pull request that updates this table.

| Dependency | Pin | Source of truth | Checked |
| --- | --- | --- | --- |
| Rust toolchain | 1.100.1 (`rust-toolchain.toml`; MSRV 1.100) | gpuicn `release-pins.toml` `[rust]` | 2026-12-09, Claude for Arya |
| gpuicn | `=0.16.3` (tag `v0.16.3`), crate mode, `syntect` on native | crates.io `gpuicn` | 2026-12-23, release automation |
| GPUI Kit | `gpui-kit =1.1.0` (`69b14e8`), features `gpui-pre` (Kit's name for "use GPUI"; it pulls the official crates), `x11` and `component` | gpuicn `release-pins.toml` `[gpui_kit]` | 2026-12-21, Claude for Arya |
| GPUI runtime | `gpui_platform =0.3.0` (official GPUI, zed-industries/gpui tag `v0.3.0`, `531fd5d`) | gpuicn `release-pins.toml` `[gpui]` | 2026-12-16, Claude for Arya |
| GPUI patches | Upstream v0.3.0 with Matty’s twenty-one local patches | [Pinned commit, order and expected tree](../patches/gpui/series.json) | 2026-12-22, Claude for Arya |
| GPUI Kit patches | `gpui-base` 1.1.0 from crates.io with Matty's four local patches (no break right after a link's `https://`, #2151; dragging text into and out of a selection; a box saying that its text may be moved; text drawn for the first time redraws the whole window to learn the selection order only while a selection runs across texts) | [patches/gpui-base](../patches/gpui-base) and the checksum in `scripts/prepare-gpui.py` | 2026-12-22, Claude for Arya |
| gpui-icons | `=0.11.0` (Lucide 1.89.0) | gpuicn `release-pins.toml` `[gpui_icons]` | 2026-12-16, Claude for Arya |
| IBM Plex Sans and Mono fonts | Google Fonts static instances (Plex Sans v23, Plex Mono v20; Mono Medium given the typographic family name "IBM Plex Mono" so it joins its family), `crates/matty-app/assets/fonts` | Google Fonts API, OFL | 2026-11-07, Claude for Arya |
| Web toolchain | `nightly-2026-11-28` with `rust-src` (atomics, `-Z build-std`), wasm-bindgen CLI = Cargo.lock's `wasm-bindgen`, binaryen 132 | gpuicn `release-pins.toml` `[wasm]`; `scripts/web` | 2026-12-09, Claude for Arya |

Gaps Matty reported in gpuicn, and their status, are listed in [`gpuicn-gaps.md`](gpuicn-gaps.md).

## How gpuicn is consumed

`crates/matty-app` uses gpuicn in **crate mode** (`gpuicn.toml`,
`mode = "crate"`): `src/ui/mod.rs` re-exports the `gpuicn` crate, so code
reads `ui::button::Button` and so on. A component is ejected (`gpuicn eject
<name>`) only to fix a bug that is also reported upstream; Matty never keeps a
local substitute for a gpuicn component.

Import GPUI types through `gpui_kit` so Matty and gpuicn share one set of GPUI
types.

## Matty’s GPUI patches

Run `python3 scripts/prepare-gpui.py` before Cargo. The script fetches one
commit from zed-industries/gpui, applies [the series](../patches/gpui/series.json)
in a private Git index and checks the resulting Git tree before installing
it in ignored `vendor/gpui`. Repeat runs work offline. Writing the same
code again keeps its file times (`target/gpui.times`), so cargo doesn't
build GPUI again. If the checkout has
changed, move that directory aside to preserve any edits and run again.

The first five patches preserve Apple video surface formats, scoped redraws
(including Matty’s `App::set_nested_view_caching` call), Linux fallback
color emoji, shader source handling and web image optimizations. Together
they reproduce the code at `9bc643af558d0716ea846b1e7379f825dcdb0187`
excluding the fork’s README. The sixth shrinks images drawn much smaller
than their source before they reach the atlas, so avatars and emoji do not
alias: a port of zed-industries/gpui#647, to drop once a GPUI release
includes it. The seventh lets the Linux clipboard take images: on X11 and
Wayland GPUI wrote only an item's text, so Copy image copied nothing
there. It is zed-industries/gpui#715, merged upstream; drop it once
Matty's GPUI pin includes that change. The eighth and ninth are Matty's own
performance fixes (#784), not yet proposed upstream. The eighth narrows what
redraws: a view that checked one focus handle redraws only when that handle
gains or loses focus, a keyboard/touch modality switch redraws only the
views that read that modality, an unhovered element no longer subscribes to
modality changes, and `InteractiveText` listens for mouse moves only when
it has a hover listener or clickable ranges. The ninth keeps shaped lines
for up to 4096 lines across frames, schedules an animated image's next
frame on a timer instead of redrawing every frame, and shapes ASCII runs
the primary font covers as one span. The tenth makes view caching hold
for views nested inside a reused one, forgets a view's focus and modality
dependencies when it renders again, and keeps an element's hover state
right on its first paint. The eleventh keeps unrequested layout nodes for
up to 64 frames (8,192 nodes), builds the tab-stop map only when asked,
records each element state once per frame, caches an element's
interactivity style across layout, prepaint and paint, and dispatches
mouse moves only to the listeners that want them. The twelfth shapes
wrapped lines without copying their text, skips shaping text that
clearly overflows its width when truncating, and caches each font's
glyph coverage. The thirteenth keeps the wgpu renderer's bind groups
from frame to frame and merges a frame's glyph-atlas uploads into
bands. The fourteenth keeps a link's scheme with the rest of it: no line
break right after `https://` (#2151). The fifteenth hit-tests nothing
while the pointer is outside the window, so a post the pointer left from
no longer stays hovered (zed-industries/gpui#589, until it lands upstream),
and on Windows keeps the window hovered when the pointer moves between its
client area and its caption or window buttons. The sixteenth keeps the
hover state layout reads (and so the text color a label inherits) in step
with the hit test paint uses when the hit test changes without a mouse
move, so a sidebar row's text no longer stays highlighted after its
background has gone (zed-industries/gpui#838; the fix waits for a pull
request slot upstream). The seventeenth keeps a drag Matty doesn't take,
such as text, going on Wayland until it leaves the window; it goes once
upstream does the same. The eighteenth raises a window with an activation
token another program handed over, such as a notification service's:
Wayland compositors keep a window that asks without one in the background.
The nineteenth lets a view take text dragged from another app with
`on_drop::<DraggedText>`, next to `ExternalPaths` for files, on Wayland, X11,
Windows and macOS, and lets an element drag text of its own
(`App::start_text_drag`), which the third `gpui-base` patch uses to drag
selected text. The text's own glyphs, faded, follow the pointer
(`Window::text_drag_preview`): they move within the last frame, so a move of
dragged text redraws only what it is over.
The twentieth makes that drag the platform's own, so that it goes on into
other apps (`ExternalDragPayload::Text`): on Wayland from the start, with a
picture of the text that the compositor moves, and on macOS once the pointer
leaves the window. X11 and Windows keep it in the window.
zed-industries/gpui#444, #445 and #641 rework outgoing drags and
`FileDropEvent::Ended`: port both onto them when they are in the pin.
The twenty-first keeps the sixth's shrinking off the frame for large
pictures. A picture over a megapixel took 80 to 240 ms to shrink on the main
thread for each new size, so zooming a photo or a PDF page stuttered at every
step. Now a picture already in the atlas at another size draws that one until
its new size, shrunk on a background thread, is ready. A large picture drawn
shrunk for the first time shows a quick draft (the middle source pixel of
each) until its proper shrink replaces it. One shrink runs at a time per
picture, the newest size asked for runs next, and finished shrinks not drawn
within 120 frames are dropped. Smaller pictures still shrink in the frame,
and every picture at rest is the same as before. The wgpu atlas also writes a
picture with a texture of its own straight from its bytes, without the copy
it kept for the next flush: a 48 MB page took 55 ms to upload, now 12 ms.
Cargo points all 19 GPUI packages at the
same workspace because sibling crates use path dependencies. Mixing sources
would give the same GPUI types separate identities. gpuicn builds against
upstream GPUI independently.

The same script also unpacks GPUI Kit's `gpui-base` crate at the version
Cargo.lock names, checks it against the crates.io checksum kept in the
script, applies `patches/gpui-base/*.patch` in order and installs it in
ignored `vendor/gpui-base`, which Cargo.toml patches in. A GPUI Kit bump
moves the checksum and rebases these patches, or drops them once Kit has
the fix.

## Changing a pin

1. Read the gpuicn release notes and its `release-pins.toml` for the new
   release.
2. Update `[workspace.dependencies]` in `Cargo.toml`, `rust-toolchain.toml`
   and the CI toolchain together, then this table with the date and who
   checked.
3. For a GPUI bump, check out the new upstream tag in a clean directory.
   Apply the series with `git apply --index` in manifest order. Review each
   change against upstream, remove fixes already included and regenerate
   any patches that need porting with `git diff --cached --full-index`
   against the preceding step. Record the upstream commit, reviewed
   `git write-tree` result and order together. Check Cargo paths and profiles
   for renamed crates. Prepare from scratch and run
   `cargo test -p gpui --features test-support --lib` in `vendor/gpui`.
4. Run the full CI locally (`cargo clippy`, `cargo test`, `scripts/check-no-gpui.sh`)
   and attach before/after screenshots when anything visible changes.
