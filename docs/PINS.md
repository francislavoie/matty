# Upstream pins

Matty pins its UI stack exactly. These versions move together: gpuicn is
built and tested against one GPUI Kit release, which in turn pins one
GPUI release. **Recheck before each milestone and never upgrade
silently**: a pin change is its own pull request that updates this table.

| Dependency | Pin | Source of truth | Checked |
| --- | --- | --- | --- |
| Rust toolchain | 1.101.0 (`rust-toolchain.toml`; MSRV 1.100) | gpuicn `release-pins.toml` `[rust]` | 2026-12-25, Claude for Arya |
| gpuicn | `=0.18.2` (tag `v0.18.2`), crate mode, `syntect` on native | crates.io `gpuicn` | 2026-12-29, release automation |
| GPUI Kit | `gpui-kit =1.1.0` (`69b14e8`), features `gpui-pre` (Kit's name for "use GPUI"; it pulls the official crates), `x11` and `component` | gpuicn `release-pins.toml` `[gpui_kit]` | 2026-12-21, Claude for Arya |
| GPUI runtime | `gpui_platform =0.3.0` (official GPUI, zed-industries/gpui tag `v0.3.0`, `531fd5d`) | gpuicn `release-pins.toml` `[gpui]` | 2026-12-16, Claude for Arya |
| GPUI patches | Upstream v0.3.0 with Matty’s thirty-seven local patches | [Pinned commit, order and expected tree](../patches/gpui/series.json) | 2026-12-29, Claude for Arya |
| GPUI Kit patches | `gpui-base` 1.1.0 from crates.io with Matty's local patches (no break right after a link's `https://`, #2151; dragging text into and out of a selection; a box saying that its text may be moved; text drawn for the first time redraws the whole window to learn the selection order only while a selection runs across texts; a wrapped line's row widths read from the glyphs at its wraps; opening or closing a dialog redraws only the view it is in; a scrollbar fades without the view around it being drawn again) | [patches/gpui-base](../patches/gpui-base) and the checksum in `scripts/prepare-gpui.py` | 2026-12-25, Claude for Arya |
| gpui-icons | `=0.11.0` (Lucide 1.89.0) | gpuicn `release-pins.toml` `[gpui_icons]` | 2026-12-16, Claude for Arya |
| IBM Plex Sans and Mono fonts | Google Fonts static instances (Plex Sans v23, Plex Mono v20; Mono Medium given the typographic family name "IBM Plex Mono" so it joins its family), `crates/matty-app/assets/fonts` | Google Fonts API, OFL | 2026-11-07, Claude for Arya |
| Web toolchain | `nightly-2026-11-28` with `rust-src` (atomics, `-Z build-std`), wasm-bindgen CLI = Cargo.lock's `wasm-bindgen`, binaryen 132 | gpuicn `release-pins.toml` `[wasm]`; `scripts/web` | 2026-12-09, Claude for Arya |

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
The twenty-second loads the OpenGL driver on Linux only when it is needed.
GPUI looked for Vulkan and OpenGL adapters together, and the OpenGL driver
then stayed in memory for good, also when Vulkan won. Now it looks at Vulkan
alone first, and at both when Vulkan has no adapter that works or only one
that an OpenGL adapter could rank above (a virtual GPU or software
rendering). The adapter it picks is the same.
The twenty-third lets a quad fade or slide without anything being drawn
again (`Window::paint_animated_quad`). The scene keeps how the quad looks over
time, and the window applies that right before each present, as it already
does for turning SVGs. `patches/gpui-base/07-scrollbar-fade.patch` fades
scrollbars with it.
The twenty-fourth gives back the memory of a frame much larger than those
that follow it. The element arena and Taffy's node storage kept the size of
the largest frame ever drawn. Now, every 128 frames, the arena frees the
chunks none of them used, and the layout tree starts afresh (at the price of
one frame laid out from scratch) when it has room for more than four times
the nodes any of them had.
The twenty-fifth limits the lines the ninth keeps by their memory instead of
their number: about 1 MB of wrapped and 1 MB of unwrapped lines, the most
recently used ones, besides those a view still holds. Each message has two
invisible lines of about 150 characters for copying, so 4096 lines could hold
far more memory than the text they were kept for.
The twenty-sixth redraws the views that a focus move made while drawing
leaves behind, as when a dialog takes the focus as it mounts and gives it
back as it goes, and redraws a view that asked whether focus is within an
element only when the answer changes.
The twenty-seventh draws the window again after the graphics driver has reset
while it runs on Wayland: the frame that finds the device lost counted as
presented, so the window waited for the compositor to answer a frame it never
got, and stayed frozen until Matty was restarted.
The twenty-eighth brings the web app back when the browser takes its
graphics away, as it does when its graphics process crashes. The page stayed
blank until it was reloaded. Now the web platform makes a new device for the
same canvas and draws everything again, as GPUI already does on Linux. When
that fails for five seconds, or the device is lost six times in a row, it
adds a paragraph that `crates/matty-web/web/index.html` turns into a message.
The twenty-ninth plays an animated image without drawing its view again: a
GIF in a channel laid out and painted the whole message list for each of its
frames. The scene keeps which image a sprite shows and where, and the window
gives it the frame that is due right before each present, as it does for the
quads of the twenty-third, then sleeps until the next frame is due. The atlas
lets go of frames as before. Images still stand still in a window that isn't
active and with reduced motion. A frame that asks for 10 ms or less now shows
for 100 ms, as in browsers.
The thirtieth keeps the frame when a window only moves. Each step of a drag
laid out and painted the whole window, although nothing in it depends on
where it is on the screen. Observers of the window's bounds still hear of each
step, and a move that comes with a new size or scale draws as before. On X11
a move no longer reports a resize as well.
The thirty-first paints only what changed where the processor does the
graphics card's work, as in many virtual machines and remote desktops. There,
painting a window's pixels took most of a frame, even for one letter. The
wgpu renderer keeps the last frame, compares a hash of what is painted in each
64 pixel tile, paints the rectangle around the tiles that differ and copies
the frame to the window. It paints all of it after a resize, when a picture
takes the place of another in the atlas, and where the window lets what is
behind it through. A graphics card is not affected, nor is the web app.
The thirty-second draws every view again while a screen reader is on. What a
screen reader is told about the window is built by drawing it, so a view that
kept its last frame was missing from it: in Matty, the sidebar and the
messages.
Cargo points all 19 GPUI
packages at the same workspace because sibling crates use path dependencies.
Mixing sources would give the same GPUI types separate identities. gpuicn
builds against upstream GPUI independently.

The same script also unpacks GPUI Kit's `gpui-base` crate at the version
Cargo.lock names, checks it against the crates.io checksum kept in the
script, applies `patches/gpui-base/*.patch` in order and installs it in
ignored `vendor/gpui-base`, which Cargo.toml patches in. A GPUI Kit bump
moves the checksum and rebases these patches, or drops them once Kit has
the fix.

`06-text-rows.patch` is Matty's own fix, not yet proposed upstream. A
selectable text measures its rows twice a frame, for the text cursor and for
the mouse. Each row looked its two ends up from the start of the line, so the
cost grew with the square of the line's length: a 512 KB file on one line took
seconds a frame. A row now reads its ends from the glyphs the line wraps at,
as painting and the selection highlight do. Unwrapped right-to-left text on
Linux also gets its real width: it was as wide as its first letter.

It also unpacks [Blood PDF](https://github.com/karyalabs/blood-pdf), which
shows PDF attachments, in ignored `vendor/blood-pdf`. A release there holds
the source of its Rust crates and of the hayro-interpret they change; the
other crates of its engine come from crates.io, as `Cargo.lock` says. The
script keeps the release's version and SHA-256 in `BLOOD_PDF`;
`packaging/linux/flathub/prepare.py` reads them from there. To take a newer
one, change `rust/Cargo.toml`'s version in blood-pdf, which publishes it, copy
the checksum from that release's notes, and let `cargo check` update
`Cargo.lock`. It builds on the same GPUI version as Matty, and
`[patch.crates-io]` gives it Matty's copy.

The script also prepares `cosmic-text`, the text library GPUI uses on Linux and
the web, from `patches/cosmic-text`. `01-skip-fonts-without-the-character.patch`
is about characters the app's own font lacks. For each word with one, the
library tried every installed font in turn until one had it, and forgot the
answer. It now skips the fonts that lack the character and remembers which ones
have it. The order of the fonts, and so the font each character gets, stays the
same. `02-weights-without-the-files.patch` goes with the `fontdb` patch below:
the first text in each weight opened every font file to see which ones can
change their weight, and `fontdb` now tells. 0.19.0 is its newest release;
offer the changes upstream before the next one, and drop each patch with the
release that has it.

`fontdb` lists the fonts for it on Linux, and comes from `patches/fontdb`.
`01-remember-font-files.patch` is about launch: fontdb opened every font file
on the computer each time, which takes an old hard disk many seconds right
after it starts. It now keeps what it read in `~/.cache/fontdb/faces` and opens
a file again only when it changed. Which files there are is still read from the
font folders each time, so the list and its order stay the same. The file can
be deleted at any time. 0.23.0 is the version cosmic-text uses;
`usvg` brings a newer one, which stays as it is.

The script prepares `syntect`, which colors code blocks, the same way from
`patches/syntect`. `01-no-endless-loop.patch` ends a loop: on some code, such
as a comment at the end of a line of JavaScript, the parser went around between
the same contexts without reading on, and the app froze for good. Past 33
contexts entered at one place, Sublime Text's own limit, it now steps over a
character. syntect fixes this upstream after 5.3.0; drop the patch with the
release that has it.

`02-time-limit.patch` is Matty's own. Coloring runs on the main thread over
text anyone can post, and a message made for it took seconds. A text now has a
quarter of a second and 10 µs a byte; the lines after that stay plain. In 5,612
real files nothing used more than a third of that. The limit is looked at
between two searches, so `patches/onig_sys` ends a single long one: Oniguruma,
the C library that runs the regular expressions, counts only its steps back,
and on a long line every one of those can be followed by thousands of steps
forward. A search now stops after 20 million steps, about 0.2 seconds; the
longest in those files takes 14 million, on a line of 400 KB.

The script prepares `wgpu-hal`, the part of wgpu that talks to graphics drivers,
from `patches/wgpu-hal`. Both patches are about OpenGL, which Matty uses on
Linux where there is no Vulkan driver for the graphics card.
`01-opengl-on-wayland.patch`: wgpu 31 asks for a window that can also draw to a
pbuffer, and Mesa has none on Wayland, so wgpu found no OpenGL there at all. Up
to wgpu 30 Mesa got the two wishes one after the other and kept the last.
`02-opengl-before-4-3.patch`: a card below OpenGL 4.3 may list storage buffers
as an extension, but the shader writer refuses to use them, so the card could
not be used. Without them GPUI draws as it does with WebGL. 31.0.1 is the newest
release; offer both upstream before the next one, and drop each with the release
that has it.

The script prepares `zbus` 5, which talks to D-Bus on Linux, from
`patches/zbus`. `01-ignore-unknown-header-fields.patch` fixes RUSTSEC-2026-0724:
one message with a header field or flag that zbus didn't know ended the
connection, and with it notifications, the tray icon, idle status and the
keyring until Matty was started again. zbus 6.9.0 has the fix, but there is no
zbus 5 release with it, and accesskit_unix and atspi (screen readers) still need
zbus 5. Everything else is on zbus 6: `patches/gpui/36-zbus-6.patch` moves GPUI
to ashpd 0.14, and on Linux Matty uses `zbus-secret-service-keyring-store` 2 by
itself, since keyring 4 brings zbus 5. Go back to keyring with a release on
zbus 6. Drop the zbus patch with a zbus 5 release that has the fix, or when
nothing needs zbus 5 any more. A
patch that fixes a published flaw says so in a `Fixes: <advisory>` line, and
`scripts/ci/security-notices.py` then leaves that flaw out of its list.

## Changing a pin

1. Read the gpuicn release notes and its `release-pins.toml` for the new
   release.
2. Update `[workspace.dependencies]` in `Cargo.toml`, `rust-toolchain.toml`
   and the CI toolchain together, for gpuicn the version in
   `crates/matty-app/gpuicn.toml` too, then this table with the date and who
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
