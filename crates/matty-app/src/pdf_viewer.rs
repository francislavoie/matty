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
/// How long the worker may take to open the file, or to answer while pages
/// are asked for, before the viewer gives up on it: a malicious file
/// (a decompression bomb, a pathological content stream) can keep hayro
/// busy for ever, and a thread can't be killed, so the worker is abandoned
/// and the file downloads instead.
pub const BUDGET: std::time::Duration = std::time::Duration::from_secs(10);
/// How often the viewer checks the budget.
const BUDGET_CHECK: std::time::Duration = std::time::Duration::from_millis(250);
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
    /// More than [`MAX_BYTES`], whatever size the server said.
    TooLarge,
    /// The worker took longer than [`BUDGET`] to open it or render a page.
    TooSlow,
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
    /// Tells the worker to stop before its next page.
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    _pump: Option<Task<()>>,
    /// When the bytes came, for the time to the first page in the log.
    started: Option<web_time::Instant>,
    /// Since when the viewer has waited on the worker (opening, or a page
    /// it asked for), on the executor's clock; `None` while nothing is due.
    waiting_since: Option<std::time::Instant>,
    _watchdog: Option<Task<()>>,
    #[cfg(test)]
    fault: Fault,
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
            cancelled: Arc::default(),
            _pump: None,
            started: None,
            waiting_since: None,
            _watchdog: None,
            #[cfg(test)]
            fault: Fault::None,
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
        // The server's size picked the viewer; the bytes that came decide.
        if bytes.len() as u64 > MAX_BYTES {
            cx.emit(PdfEvent::Failed(PdfFailure::TooLarge));
            return;
        }
        #[cfg(test)]
        let fault = self.fault;
        #[cfg(not(test))]
        let fault = Fault::None;
        let Some((requests, replies)) = spawn_worker(bytes, self.cancelled.clone(), fault) else {
            cx.emit(PdfEvent::Failed(PdfFailure::Unavailable));
            return;
        };
        self.requests = Some(requests);
        self.waiting_since = Some(cx.background_executor().now());
        self._watchdog = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BUDGET_CHECK).await;
                if this.update(cx, |this, cx| this.check_budget(cx)).is_err() {
                    break;
                }
            }
        }));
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

    /// Gives up on a worker that took longer than [`BUDGET`]: it is told to
    /// stop and left to finish on its own, and the viewer falls back.
    fn check_budget(&mut self, cx: &mut Context<Self>) {
        let Some(since) = self.waiting_since else {
            return;
        };
        if self.requests.is_none() || cx.background_executor().now() - since < BUDGET {
            return;
        }
        tracing::warn!("a PDF took too long to open or render; giving up on it");
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.requests = None;
        self._pump = None;
        self.waiting_since = None;
        cx.emit(PdfEvent::Failed(PdfFailure::TooSlow));
    }

    /// Whether a page asked for hasn't come yet.
    fn pages_due(&self) -> bool {
        self.asked.iter().any(|(page, density)| {
            self.rendered
                .get(page)
                .is_none_or(|rendered| rendered.density < *density)
        })
    }

    fn take_reply(&mut self, reply: Reply, cx: &mut Context<Self>) {
        // An answer restarts the clock while more pages are due.
        let now = cx.background_executor().now();
        self.waiting_since = None;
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
                if self.pages_due() {
                    self.waiting_since = Some(now);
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
    pub fn want(&mut self, wants: impl IntoIterator<Item = (usize, f32)>, cx: &App) {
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
            self.waiting_since
                .get_or_insert(cx.background_executor().now());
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
        // A page rendering now finishes, but no other starts; the worker
        // then ends and the parsed file goes with it.
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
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

/// A failure the tests make the worker meet, where hayro could.
#[derive(Clone, Copy, Debug, Default)]
enum Fault {
    #[default]
    None,
    /// Panics while reading the pages, after the file parsed.
    #[cfg(test)]
    Setup,
    /// Panics rendering a page.
    #[cfg(test)]
    Render,
    /// Takes this many milliseconds to render a page.
    #[cfg(test)]
    SlowRender(u64),
}

impl Fault {
    /// Meets the fault at `point` ("setup" or "render"), if it is there.
    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn at(self, point: &str) {
        #[cfg(test)]
        match (self, point) {
            (Self::Setup, "setup") => panic!("injected setup panic"),
            (Self::Render, "render") => panic!("injected render panic"),
            (Self::SlowRender(ms), "render") => {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            }
            _ => {}
        }
        #[cfg(not(test))]
        let _ = point;
    }
}

#[cfg(not(target_family = "wasm"))]
fn spawn_worker(
    bytes: Arc<[u8]>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    fault: Fault,
) -> Option<(
    std::sync::mpsc::Sender<Vec<Request>>,
    async_channel::Receiver<Reply>,
)> {
    let (requests, inbox) = std::sync::mpsc::channel();
    let (outbox, replies) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("pdf".into())
        .spawn(move || worker(bytes, inbox, outbox, &cancelled, fault))
        .ok()?;
    Some((requests, replies))
}

#[cfg(target_family = "wasm")]
fn spawn_worker(
    _bytes: Arc<[u8]>,
    _cancelled: Arc<std::sync::atomic::AtomicBool>,
    _fault: Fault,
) -> Option<(
    std::sync::mpsc::Sender<Vec<Request>>,
    async_channel::Receiver<Reply>,
)> {
    None
}

/// Parses the file, then renders pages as they are asked for, the newest
/// request first, until the view lets go of the document or cancels.
/// Every call into hayro is caught: a panic on a malformed file becomes a
/// failure the viewer falls back from, with no crash report.
#[cfg(not(target_family = "wasm"))]
fn worker(
    bytes: Arc<[u8]>,
    inbox: std::sync::mpsc::Receiver<Vec<Request>>,
    outbox: async_channel::Sender<Reply>,
    cancelled: &std::sync::atomic::AtomicBool,
    fault: Fault,
) {
    use crate::crash::caught;
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::{LoadPdfError, Pdf};
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
    use std::sync::atomic::Ordering;

    let pdf = match caught(|| Pdf::new(Arc::new(bytes))) {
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
    let read = caught(|| {
        fault.at("setup");
        let pages = pdf.pages();
        let sizes: Vec<(f32, f32)> = pages.iter().map(|page| page.render_dimensions()).collect();
        (pages, sizes)
    });
    let Ok((pages, sizes)) = read else {
        let _ = outbox.send_blocking(Reply::Failed(PdfFailure::Broken));
        return;
    };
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
        if cancelled.load(Ordering::Relaxed) {
            return;
        }
        let Some(request) = queue.pop() else { continue };
        queue.retain(|queued| queued.page != request.page);
        let Some(page) = pages.get(request.page) else {
            continue;
        };
        let density = capped(sizes[request.page], request.density);
        let pixmap = caught(|| {
            fault.at("render");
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
        });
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
        let (requests, replies) =
            spawn_worker(bytes, Arc::default(), Fault::None).expect("a worker");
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
            let (_requests, replies) =
                spawn_worker(Arc::from(bytes), Arc::default(), Fault::None).unwrap();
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

    fn fixture() -> Arc<[u8]> {
        Arc::from(crate::preview::PDF_FIXTURE)
    }

    /// A panic while reading the pages, after the file parsed, says the
    /// file is broken, so the viewer falls back to downloading it.
    #[test]
    fn a_panic_while_opening_says_broken() {
        let (_requests, replies) = spawn_worker(fixture(), Arc::default(), Fault::Setup).unwrap();
        assert!(matches!(
            replies.recv_blocking(),
            Ok(Reply::Failed(PdfFailure::Broken))
        ));
        assert!(replies.recv_blocking().is_err(), "the worker ends");
    }

    /// A panic rendering a page says so, and the worker stops.
    #[test]
    fn a_panicking_page_says_so_and_the_worker_stops() {
        let (requests, replies) = spawn_worker(fixture(), Arc::default(), Fault::Render).unwrap();
        assert!(matches!(replies.recv_blocking(), Ok(Reply::Opened(_))));
        requests
            .send(vec![Request {
                page: 0,
                density: 1.,
            }])
            .unwrap();
        assert!(matches!(
            replies.recv_blocking(),
            Ok(Reply::Page { image: None, .. })
        ));
        assert!(replies.recv_blocking().is_err(), "the worker ends");
    }

    /// Cancelled while a page renders, the worker starts no other page and
    /// ends, letting go of the parsed file.
    #[test]
    fn a_cancelled_worker_renders_no_more_pages() {
        let cancelled: Arc<std::sync::atomic::AtomicBool> = Arc::default();
        let (requests, replies) =
            spawn_worker(fixture(), cancelled.clone(), Fault::SlowRender(200)).unwrap();
        assert!(matches!(replies.recv_blocking(), Ok(Reply::Opened(_))));
        let pages = (0..4).map(|page| Request { page, density: 1. }).collect();
        requests.send(pages).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut rendered = 0;
        while let Ok(reply) = replies.recv_blocking() {
            assert!(matches!(reply, Reply::Page { .. }));
            rendered += 1;
        }
        assert!(
            rendered <= 1,
            "only the page under way finished: {rendered}"
        );
    }

    /// The server's size let the viewer open it, but the bytes that came
    /// are over the limit: it falls back to downloading.
    #[gpui_kit::test]
    fn bytes_over_the_limit_fall_back(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let doc = cx.new(|_| PdfDocument::new("f".into()));
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&doc, move |_, event: &PdfEvent, _| {
                events.borrow_mut().push(event.clone())
            })
            .detach();
        });
        let huge: Arc<[u8]> = Arc::from(vec![0u8; usize::try_from(MAX_BYTES).unwrap() + 1]);
        doc.update(cx, |doc, cx| doc.load(huge, cx));
        cx.run_until_parked();
        assert_eq!(*events.borrow(), [PdfEvent::Failed(PdfFailure::TooLarge)]);
    }

    /// A panic rendering a page is caught without a crash report, so the
    /// next launch asks about none. A separate process keeps the global
    /// panic hook and log folder out of the other tests.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_caught_render_panic_writes_no_crash_report() {
        const INJECT: &str = "MATTY_TEST_PDF_PANIC";
        if std::env::var_os(INJECT).is_some() {
            let _logs =
                crate::logging::init(crate::logging::default_dir().as_deref(), Default::default());
            crate::crash::install();
            let (requests, replies) =
                spawn_worker(fixture(), Arc::default(), Fault::Render).unwrap();
            assert!(matches!(replies.recv_blocking(), Ok(Reply::Opened(_))));
            requests
                .send(vec![Request {
                    page: 0,
                    density: 1.,
                }])
                .unwrap();
            assert!(matches!(
                replies.recv_blocking(),
                Ok(Reply::Page { image: None, .. })
            ));
            return;
        }
        let state = tempfile::tempdir().unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("pdf_viewer::tests::a_caught_render_panic_writes_no_crash_report")
            .env(INJECT, "1")
            .env("XDG_STATE_HOME", state.path())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        let logs = state.path().join("matty/logs");
        assert!(logs.exists(), "the child logged there");
        assert!(
            crate::crash::take_pending_in(&logs).is_none(),
            "no crash report for the next launch"
        );
    }

    /// A page that takes longer than the budget (a malicious file keeping
    /// hayro busy) fails the document, and the worker is told to stop.
    #[gpui_kit::test]
    fn a_page_past_the_budget_gives_up(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.executor().allow_parking();
        let doc = cx.new(|_| {
            let mut doc = PdfDocument::new("f".into());
            doc.fault = Fault::SlowRender(1500);
            doc
        });
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&doc, move |_, event: &PdfEvent, _| {
                events.borrow_mut().push(event.clone())
            })
            .detach();
        });
        doc.update(cx, |doc, cx| doc.load(fixture(), cx));
        for _ in 0..400 {
            cx.run_until_parked();
            if doc.read_with(cx, |doc, _| doc.page_count().is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(*events.borrow(), [PdfEvent::Opened]);
        doc.update(cx, |doc, cx| doc.want([(0, 1.)], cx));
        // Within the budget, nothing gives up.
        cx.executor().advance_clock(BUDGET / 2);
        cx.run_until_parked();
        assert_eq!(events.borrow().len(), 1);
        // Past it, while the page still renders, the document fails.
        cx.executor().advance_clock(BUDGET);
        cx.run_until_parked();
        assert_eq!(
            events.borrow().last(),
            Some(&PdfEvent::Failed(PdfFailure::TooSlow))
        );
        assert!(doc.read_with(cx, |doc, _| {
            doc.cancelled.load(std::sync::atomic::Ordering::Relaxed)
        }));
    }
}
