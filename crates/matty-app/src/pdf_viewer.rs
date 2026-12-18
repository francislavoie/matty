//! PDF attachments in the lightbox: the pages are the images of a strip
//! (`LightboxLayout::Strip`), one column to scroll through as in any PDF
//! viewer, fitted to the window's width; Ctrl or Cmd with the wheel and the
//! zoom buttons zoom, Left and Right go to the previous and next page, and
//! "3 of 12" follows the page most in view.
//!
//! hayro (pure Rust, no `unsafe`) parses and renders on a worker thread of
//! the document's own, which holds the parsed file and its font caches.
//! Pages render lazily, the one shown first and then its neighbours, at the
//! window's scale and again sharper as the zoom asks for it; pages far from
//! the one shown are let go. A file over [`MAX_BYTES`] or [`MAX_PAGES`], a
//! password-protected or broken one, or a page that panics the renderer
//! falls back to downloading and opening the file as before.
//!
//! The web build has no threads to render on; it opens PDFs in the browser,
//! as it always has ([`supported`]).

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Context, EventEmitter, ImageSource, RenderImage, SharedString, Task};
use gpuicn::lightbox::LightboxImage;
use image::{Frame, RgbaImage};

/// The largest PDF the viewer opens; bigger ones download instead.
pub const MAX_BYTES: u64 = 64 << 20;
/// The most pages the viewer shows; longer documents download instead.
pub const MAX_PAGES: usize = 2000;
/// The most pixels one rendered page may have (48 MB of pixels), however
/// far it is zoomed: past this the zoomed page is scaled up, not sharper.
const MAX_PIXELS: f32 = 12_000_000.;
/// The longest side of a rendered page, in pixels.
const MAX_SIDE: f32 = 8192.;
/// Pages either side of those on screen that render ahead and stay rendered.
pub const AROUND: usize = 1;
/// Logical pixels per PDF point: a page shows at its printed size at 100%.
pub const PX_PER_PT: f32 = 96. / 72.;

/// Whether this build renders PDFs.
pub fn supported() -> bool {
    cfg!(not(target_family = "wasm"))
}

/// Whether the viewer opens a file of this name and size in this build.
pub fn opens(name: &str, size: u64) -> bool {
    supported() && is_pdf(name) && size <= MAX_BYTES
}

/// Whether a file, by its name, is one the viewer opens.
pub fn is_pdf(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// Why a PDF could not be shown; it downloads and opens instead.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfFailure {
    /// It needs a password.
    Encrypted,
    /// hayro could not read it, or panicked on it.
    Broken,
    /// It has no pages.
    Empty,
    /// More than [`MAX_PAGES`] pages.
    TooLong,
    /// The bytes could not be had, or this build renders no PDFs.
    Unavailable,
}

/// What a document tells its view.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfEvent {
    /// The file parsed: its page count and sizes are known.
    Opened,
    /// Page `n` rendered, or rendered sharper.
    Page(usize),
    /// It cannot be shown.
    Failed(PdfFailure),
}

/// A page render: which page, at how many pixels per point.
#[derive(Clone, Copy, Debug)]
struct Request {
    page: usize,
    density: f32,
}

/// The worker's answers.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
enum Reply {
    Opened(Vec<(f32, f32)>),
    Failed(PdfFailure),
    Page {
        page: usize,
        density: f32,
        image: Option<RenderImage>,
    },
}

/// One rendered page.
struct Rendered {
    density: f32,
    image: Arc<RenderImage>,
}

/// One PDF attachment open in the viewer: its pages' sizes once parsed,
/// the pages rendered so far and the worker that renders them.
pub struct PdfDocument {
    file_id: SharedString,
    /// Page sizes in points, once parsed.
    sizes: Option<Vec<(f32, f32)>>,
    rendered: HashMap<usize, Rendered>,
    /// The density each page was last asked at, so the same render is
    /// asked for once.
    asked: HashMap<usize, f32>,
    /// Blank pages to show until a page renders, by aspect ratio.
    blanks: HashMap<(u32, u32), Arc<RenderImage>>,
    requests: Option<std::sync::mpsc::Sender<Vec<Request>>>,
    _pump: Option<Task<()>>,
    /// When the bytes came, for the time to the first page in the log.
    started: Option<web_time::Instant>,
}

impl EventEmitter<PdfEvent> for PdfDocument {}

impl PdfDocument {
    pub fn new(file_id: SharedString) -> Self {
        Self {
            file_id,
            sizes: None,
            rendered: HashMap::new(),
            asked: HashMap::new(),
            blanks: HashMap::new(),
            requests: None,
            _pump: None,
            started: None,
        }
    }

    pub fn file_id(&self) -> &SharedString {
        &self.file_id
    }

    /// The page count, once parsed.
    pub fn page_count(&self) -> Option<usize> {
        self.sizes.as_ref().map(Vec::len)
    }

    /// Starts parsing `bytes` on a worker thread; [`PdfEvent::Opened`] or
    /// [`PdfEvent::Failed`] follows.
    pub fn load(&mut self, bytes: Arc<[u8]>, cx: &mut Context<Self>) {
        if self.requests.is_some() {
            return;
        }
        self.started = Some(web_time::Instant::now());
        let Some((requests, replies)) = spawn_worker(bytes) else {
            cx.emit(PdfEvent::Failed(PdfFailure::Unavailable));
            return;
        };
        self.requests = Some(requests);
        self._pump = Some(cx.spawn(async move |this, cx| {
            while let Ok(reply) = replies.recv().await {
                if this
                    .update(cx, |this, cx| this.take_reply(reply, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn take_reply(&mut self, reply: Reply, cx: &mut Context<Self>) {
        match reply {
            Reply::Opened(sizes) => {
                tracing::info!(
                    pages = sizes.len(),
                    ms = self.elapsed_ms(),
                    "a PDF opened in the viewer"
                );
                self.sizes = Some(sizes);
                cx.emit(PdfEvent::Opened);
            }
            Reply::Failed(failure) => {
                self.requests = None;
                cx.emit(PdfEvent::Failed(failure));
            }
            Reply::Page {
                page,
                density,
                image: Some(image),
            } => {
                if self.rendered.is_empty() {
                    tracing::info!(page, ms = self.elapsed_ms(), "a PDF's first page rendered");
                }
                // A render asked for before the page went out of reach is
                // not kept.
                if self.asked.get(&page).is_none_or(|asked| *asked < density) {
                    return;
                }
                let image = Arc::new(image);
                if let Some(old) = self.rendered.insert(page, Rendered { density, image }) {
                    cx.drop_image(old.image, None);
                }
                cx.emit(PdfEvent::Page(page));
            }
            Reply::Page { image: None, .. } => {
                // The renderer panicked on a page: the rest of the file
                // can't be trusted either.
                self.requests = None;
                cx.emit(PdfEvent::Failed(PdfFailure::Broken));
            }
        }
    }

    fn elapsed_ms(&self) -> u128 {
        self.started
            .map_or(0, |started| started.elapsed().as_millis())
    }

    /// Renders each `(page, density)` (pixels per point) not rendered or
    /// asked for at that or sharper already. They go to the worker
    /// together, and it renders the last first: put the page shown last.
    pub fn want(&mut self, wants: impl IntoIterator<Item = (usize, f32)>) {
        let Some(requests) = &self.requests else {
            return;
        };
        let mut batch = Vec::new();
        for (page, density) in wants {
            let have = self
                .rendered
                .get(&page)
                .map(|rendered| rendered.density)
                .into_iter()
                .chain(self.asked.get(&page).copied())
                .fold(0., f32::max);
            if have >= density - f32::EPSILON {
                continue;
            }
            self.asked.insert(page, density);
            batch.push(Request { page, density });
        }
        if !batch.is_empty() {
            let _ = requests.send(batch);
        }
    }

    /// Lets go of every rendered page outside `keep`.
    pub fn keep(&mut self, keep: std::ops::RangeInclusive<usize>, cx: &mut App) {
        let gone: Vec<usize> = self
            .rendered
            .keys()
            .copied()
            .filter(|page| !keep.contains(page))
            .collect();
        for page in gone {
            if let Some(rendered) = self.rendered.remove(&page) {
                cx.drop_image(rendered.image, None);
            }
        }
        self.asked.retain(|page, _| keep.contains(page));
    }

    /// Lets go of everything: the worker stops and the pages leave the GPU.
    pub fn close(&mut self, cx: &mut App) {
        self.requests = None;
        self._pump = None;
        for (_, rendered) in self.rendered.drain() {
            cx.drop_image(rendered.image, None);
        }
        for (_, blank) in self.blanks.drain() {
            cx.drop_image(blank, None);
        }
        self.asked.clear();
    }

    /// The pages as lightbox images: rendered where they are, blank where
    /// they are not yet, sized at their printed size. Before the file has
    /// parsed it is one blank Letter page.
    pub fn images(&mut self, name: &SharedString, caption: &SharedString) -> Vec<LightboxImage> {
        let sizes = self.sizes.clone().unwrap_or_else(|| vec![(612., 792.)]);
        sizes
            .iter()
            .enumerate()
            .map(|(page, &(width, height))| {
                let source = match self.rendered.get(&page) {
                    Some(rendered) => ImageSource::Render(rendered.image.clone()),
                    None => ImageSource::Render(self.blank(width, height)),
                };
                LightboxImage::new(source, name.clone())
                    .dimensions(
                        (width * PX_PER_PT).round() as u32,
                        (height * PX_PER_PT).round() as u32,
                    )
                    .caption(caption.clone())
            })
            .collect()
    }

    /// The pages rendered now, in order.
    pub fn rendered(&self) -> Vec<usize> {
        let mut pages: Vec<usize> = self.rendered.keys().copied().collect();
        pages.sort_unstable();
        pages
    }

    /// Page `page`'s size in points.
    pub fn page_size(&self, page: usize) -> Option<(f32, f32)> {
        self.sizes.as_ref()?.get(page).copied()
    }

    /// A white page of the aspect `width` by `height`, small: the
    /// lightbox stretches it to the page's size.
    fn blank(&mut self, width: f32, height: f32) -> Arc<RenderImage> {
        let side = 32.;
        let scale = side / width.max(height).max(1.);
        let size = (
            ((width * scale).round() as u32).max(1),
            ((height * scale).round() as u32).max(1),
        );
        self.blanks
            .entry(size)
            .or_insert_with(|| {
                let white =
                    RgbaImage::from_pixel(size.0, size.1, image::Rgba([255, 255, 255, 255]));
                Arc::new(RenderImage::new(vec![Frame::new(white)]))
            })
            .clone()
    }
}

/// The density, in pixels per point, that a page `page_width` points wide
/// needs to look sharp drawn `drawn_width` logical pixels wide on a display
/// of `scale`: rounded up to a step of √2 so small zoom steps don't render
/// again.
pub fn density_for(drawn_width: f32, page_width: f32, scale: f32) -> f32 {
    let needed = (drawn_width / (page_width * PX_PER_PT).max(1.)).max(0.25);
    let step = 2f32.powf((needed.log2() * 2.).ceil() / 2.);
    PX_PER_PT * scale * step
}

/// The density actually rendered for a page of `size` points asked at
/// `density`, within [`MAX_PIXELS`] and [`MAX_SIDE`].
#[cfg_attr(target_family = "wasm", allow(dead_code))]
fn capped(size: (f32, f32), density: f32) -> f32 {
    let area = (size.0 * size.1).max(1.);
    density
        .min((MAX_PIXELS / area).sqrt())
        .min(MAX_SIDE / size.0.max(size.1).max(1.))
}

#[cfg(not(target_family = "wasm"))]
fn spawn_worker(
    bytes: Arc<[u8]>,
) -> Option<(
    std::sync::mpsc::Sender<Vec<Request>>,
    async_channel::Receiver<Reply>,
)> {
    let (requests, inbox) = std::sync::mpsc::channel();
    let (outbox, replies) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("pdf".into())
        .spawn(move || worker(bytes, inbox, outbox))
        .ok()?;
    Some((requests, replies))
}

#[cfg(target_family = "wasm")]
fn spawn_worker(
    _bytes: Arc<[u8]>,
) -> Option<(
    std::sync::mpsc::Sender<Vec<Request>>,
    async_channel::Receiver<Reply>,
)> {
    None
}

/// Parses the file, then renders pages as they are asked for, the newest
/// request first, until the view lets go of the document.
#[cfg(not(target_family = "wasm"))]
fn worker(
    bytes: Arc<[u8]>,
    inbox: std::sync::mpsc::Receiver<Vec<Request>>,
    outbox: async_channel::Sender<Reply>,
) {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::{LoadPdfError, Pdf};
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let pdf = match catch_unwind(|| Pdf::new(Arc::new(bytes))) {
        Ok(Ok(pdf)) => pdf,
        Ok(Err(LoadPdfError::Decryption(_))) => {
            let _ = outbox.send_blocking(Reply::Failed(PdfFailure::Encrypted));
            return;
        }
        Ok(Err(_)) | Err(_) => {
            let _ = outbox.send_blocking(Reply::Failed(PdfFailure::Broken));
            return;
        }
    };
    let pages = pdf.pages();
    let sizes: Vec<(f32, f32)> = pages.iter().map(|page| page.render_dimensions()).collect();
    let failure = match sizes.len() {
        0 => Some(PdfFailure::Empty),
        n if n > MAX_PAGES => Some(PdfFailure::TooLong),
        _ => None,
    };
    if let Some(failure) = failure {
        let _ = outbox.send_blocking(Reply::Failed(failure));
        return;
    }
    if outbox.send_blocking(Reply::Opened(sizes.clone())).is_err() {
        return;
    }
    let settings = InterpreterSettings::default();
    let cache = RenderCache::new();
    let mut queue: Vec<Request> = Vec::new();
    loop {
        if queue.is_empty() {
            match inbox.recv() {
                Ok(batch) => queue.extend(batch),
                Err(_) => return,
            }
        }
        queue.extend(inbox.try_iter().flatten());
        // The newest request is the page on screen; older ones for the
        // same page are stale.
        let Some(request) = queue.pop() else { continue };
        queue.retain(|queued| queued.page != request.page);
        let Some(page) = pages.get(request.page) else {
            continue;
        };
        let density = capped(sizes[request.page], request.density);
        let pixmap = catch_unwind(AssertUnwindSafe(|| {
            render(
                page,
                &cache,
                &settings,
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: density,
                    y_scale: density,
                    bg_color: WHITE,
                },
            )
        }));
        let image = pixmap.ok().and_then(|pixmap| {
            let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
            // Opaque on white, so premultiplied is straight; GPUI wants BGRA.
            let mut pixels = pixmap.data_as_u8_slice().to_vec();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            RgbaImage::from_raw(width, height, pixels)
                .map(|buffer| RenderImage::new(vec![Frame::new(buffer)]))
        });
        let failed = image.is_none();
        let reply = Reply::Page {
            page: request.page,
            density: request.density,
            image,
        };
        if outbox.send_blocking(reply).is_err() || failed {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfs_are_known_by_their_extension() {
        assert!(is_pdf("Q4 planning.PDF"));
        assert!(is_pdf("review-notes.pdf"));
        assert!(!is_pdf("pdf"));
        assert!(!is_pdf("notes.pdf.zip"));
    }

    #[test]
    fn density_steps_up_with_the_zoom_and_stays_within_the_cap() {
        let letter = (612., 792.);
        // A Letter page drawn at its printed size (816 px) renders at it.
        assert_eq!(density_for(816., 612., 1.), PX_PER_PT);
        // Fitted to a 1152 px column, a step of √2 up: 1154 px, not 1632.
        let column = density_for(1152., 612., 1.);
        assert!((column / PX_PER_PT - 2f32.sqrt()).abs() < 1e-4);
        // Twice its printed size on a 2x display, four times.
        assert!((density_for(1632., 612., 2.) - PX_PER_PT * 4.).abs() < 1e-3);
        // The cap holds a page at 8x within the pixel budget.
        let huge = capped(letter, density_for(816. * 8., 612., 2.));
        assert!(612. * 792. * huge * huge <= MAX_PIXELS + 1.);
    }

    #[test]
    fn the_fixture_renders_every_page() {
        let bytes: Arc<[u8]> = Arc::from(crate::preview::PDF_FIXTURE);
        let (requests, replies) = spawn_worker(bytes).expect("a worker");
        let Ok(Reply::Opened(sizes)) = replies.recv_blocking() else {
            panic!("the fixture did not open");
        };
        assert_eq!(sizes.len(), 12);
        for page in 0..sizes.len() {
            requests.send(vec![Request { page, density: 1. }]).unwrap();
            let Ok(Reply::Page {
                image: Some(image), ..
            }) = replies.recv_blocking()
            else {
                panic!("page {page} did not render");
            };
            assert_eq!(image.size(0).width.0, 612);
        }
    }

    #[test]
    fn a_broken_or_locked_pdf_says_so() {
        let open = |bytes: &[u8]| {
            let (_requests, replies) = spawn_worker(Arc::from(bytes)).unwrap();
            match replies.recv_blocking() {
                Ok(Reply::Failed(failure)) => Some(failure),
                _ => None,
            }
        };
        assert_eq!(open(b"%PDF-1.7 not really"), Some(PdfFailure::Broken));
        let truncated = &crate::preview::PDF_FIXTURE[..2000];
        assert_eq!(open(truncated), Some(PdfFailure::Broken));
        // A user password, made with Ghostscript's -sUserPassword.
        let locked = include_bytes!("pdf_viewer/locked.pdf");
        assert_eq!(open(locked), Some(PdfFailure::Encrypted));
    }
}
