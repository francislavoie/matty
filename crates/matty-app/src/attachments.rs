//! Files on their way into a post: what the composer tray shows for each
//! upload and the file facts shared with sync (PLAN §4.3 Writing, §4.6
//! Files).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    App, Context, DraggedText, ElementId, Entity, ExternalPaths, Image, ImageFormat, ImageSource,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use matty_model::attachments::{Refusal, admit};

pub use matty_model::attachments::{DEFAULT_MAX_FILE_SIZE, MAX_FILE_COUNT, format_size};

use crate::decoded_images::{self, Fit};
use crate::style::{self, TypeStyleExt as _, col, glyph, id, muted_icon};
use crate::t;
pub use crate::ui::attachment::AttachmentStatus;
use crate::ui::{
    attachment::{Attachment, attachment_group},
    lightbox::{LightboxEvent, LightboxImage, LightboxState},
    spinner::Spinner,
    theme::UiTheme,
};

/// The name a pasted image gets, the way the webapp names one: "Image
/// Pasted at 2026-12-2 09-05.png". The time keeps two pastes in one message
/// apart.
pub fn pasted_image_name(format: ImageFormat, now: &jiff::Zoned) -> SharedString {
    let extension = match format {
        ImageFormat::Jpeg => "jpeg",
        format => format.extension(),
    };
    let when = format!(
        "{}-{}-{} {:02}-{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute()
    );
    format!("{}.{extension}", t!("attachments-pasted-name", when = when)).into()
}

/// Where an upload's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadSource {
    /// A file the user picked or dropped.
    Path(PathBuf),
    /// Image bytes from the clipboard.
    Image(Arc<Image>),
    /// A file the browser handed over, held in memory: the web has no
    /// paths to read from (#1109).
    Picked(Arc<PickedFile>),
}

impl UploadSource {
    /// The bytes, for a small picture such as an emoji or a profile's: read
    /// from disk for a path, else already here.
    pub fn read(self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Path(path) => std::fs::read(path),
            Self::Image(image) => Ok(image.bytes.clone()),
            Self::Picked(file) => Ok(file.bytes.clone()),
        }
    }

    /// Whether this is a pasted picture that isn't compressed, as Windows
    /// hands over a screenshot: 33 MB for a 4K screen.
    fn is_bitmap(&self) -> bool {
        matches!(self, Self::Image(image) if image.format == ImageFormat::Bmp)
    }

    /// The source to upload, with its name: a pasted bitmap becomes the PNG
    /// it was named as, often a tenth of the size or less. Slow for a large
    /// one, so off the UI thread. A bitmap that can't be read goes as it is.
    pub fn compressed(self, name: String) -> (Self, String) {
        if !self.is_bitmap() {
            return (self, name);
        }
        let Self::Image(image) = &self else {
            return (self, name);
        };
        match bitmap_to_png(&image.bytes) {
            Ok(bytes) => {
                let png = Image::from_bytes(ImageFormat::Png, bytes);
                (Self::Image(Arc::new(png)), name)
            }
            Err(error) => {
                tracing::warn!(%error, "could not compress a pasted picture");
                let name = match name.strip_suffix(".png") {
                    Some(stem) => format!("{stem}.bmp"),
                    None => name,
                };
                (self, name)
            }
        }
    }

    /// What a message's upload sends: sync reads a file from disk as it goes.
    pub fn contents(self) -> matty_api::Contents {
        use matty_api::Contents;
        match self {
            Self::Path(path) => Contents::Path(path),
            Self::Image(image) => Contents::Bytes(image.bytes.clone()),
            Self::Picked(file) => Contents::Bytes(file.bytes.clone()),
        }
    }

    /// The picture's width and height in pixels as it is drawn, read from
    /// its header, so the lightbox shows a small one at its own size.
    fn dimensions(&self) -> Option<(u32, u32)> {
        fn read(from: impl std::io::BufRead + std::io::Seek) -> Option<(u32, u32)> {
            use image::{ImageDecoder as _, metadata::Orientation};
            let reader = image::ImageReader::new(from).with_guessed_format().ok()?;
            let mut decoder = reader.into_decoder().ok()?;
            let (width, height) = decoder.dimensions();
            // A phone's photo is often stored on its side.
            Some(match decoder.orientation().ok()? {
                Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH => (height, width),
                _ => (width, height),
            })
        }
        match self {
            Self::Path(path) => read(std::io::BufReader::new(std::fs::File::open(path).ok()?)),
            Self::Image(image) => read(std::io::Cursor::new(&image.bytes)),
            Self::Picked(file) => read(std::io::Cursor::new(&file.bytes)),
        }
    }

    /// The file's name, when it has one (a pasted image has none).
    pub fn file_name(&self) -> Option<String> {
        match self {
            Self::Path(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Self::Image(_) => None,
            Self::Picked(file) => Some(file.name.to_string()),
        }
    }
}

/// `bitmap` as a PNG.
fn bitmap_to_png(bitmap: &[u8]) -> image::ImageResult<Vec<u8>> {
    use image::{DynamicImage, ImageFormat};
    let mut picture = image::load_from_memory_with_format(bitmap, ImageFormat::Bmp)?;
    // Some apps leave the fourth byte of each pixel at zero, which would
    // make the whole picture see-through.
    if let DynamicImage::ImageRgba8(pixels) = &picture
        && pixels.pixels().all(|pixel| pixel[3] == 0)
    {
        picture = picture.into_rgb8().into();
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png)?;
    Ok(bytes.into_inner())
}

/// The pickers that hand files over themselves: the browser's, and the
/// system's on iOS, where GPUI has none.
#[cfg(any(target_family = "wasm", target_os = "ios"))]
fn pick_sources(multiple: bool) -> async_channel::Receiver<Vec<UploadSource>> {
    #[cfg(target_family = "wasm")]
    let picked = crate::web_files::pick(multiple);
    #[cfg(target_os = "ios")]
    let picked = crate::ios_files::pick(multiple);
    picked
}

/// Asks the user for files: the system's file dialog on the desktop, the
/// browser's file chooser on the web, where a file comes as its bytes
/// (#1116). Resolves to nothing when the user cancels.
#[cfg_attr(
    any(target_family = "wasm", target_os = "ios"),
    allow(unused_variables)
)]
pub fn choose_files(
    multiple: bool,
    prompt: Option<SharedString>,
    cx: &mut gpui_kit::App,
) -> impl std::future::Future<Output = Vec<UploadSource>> + 'static {
    #[cfg(any(target_family = "wasm", target_os = "ios"))]
    {
        let picked = pick_sources(multiple);
        async move { picked.recv().await.unwrap_or_default() }
    }
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple,
            prompt,
        });
        let picked = dialog_answer(receiver, crate::main_window::say_error, cx);
        async move {
            let paths = picked.await.unwrap_or_default();
            paths.into_iter().map(UploadSource::Path).collect()
        }
    }
}

/// What the system's file dialog answered: `None` when the user cancelled
/// it, and when it could not open, which `say` then tells them.
pub(crate) fn dialog_answer<T: 'static, E: std::fmt::Display, C, F>(
    answer: F,
    say: fn(SharedString, &mut App),
    cx: &App,
) -> impl Future<Output = Option<T>> + use<T, E, C, F>
where
    F: Future<Output = Result<Result<Option<T>, E>, C>> + 'static,
{
    let cx = cx.to_async();
    async move {
        match answer.await {
            Ok(Ok(picked)) => picked,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not open the file dialog");
                cx.update(|cx| say(t!("attachments-no-dialog"), cx));
                None
            }
            Err(_) => None,
        }
    }
}

/// A file read in the browser, with its name.
#[derive(Debug, PartialEq, Eq)]
pub struct PickedFile {
    pub name: SharedString,
    /// The file's size. More than `bytes` holds for a file too large for
    /// any server signed in to, which is named and sized but never read.
    pub size: u64,
    pub bytes: Vec<u8>,
    /// The same bytes as an image, for the tray's thumbnail, when the name
    /// says it is one GPUI can draw.
    pub image: Option<Arc<Image>>,
}

impl PickedFile {
    pub fn new(name: impl Into<SharedString>, bytes: Vec<u8>) -> Self {
        let name = name.into();
        let format = match extension(&name).as_str() {
            "png" => Some(ImageFormat::Png),
            "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
            "gif" => Some(ImageFormat::Gif),
            "webp" => Some(ImageFormat::Webp),
            "bmp" => Some(ImageFormat::Bmp),
            _ => None,
        };
        let image = format.map(|format| Arc::new(Image::from_bytes(format, bytes.clone())));
        Self {
            name,
            size: bytes.len() as u64,
            bytes,
            image,
        }
    }

    /// A file of `size` bytes that is too large to send, so none of it was
    /// read: the tray refuses it by its size, with its name.
    pub fn unread(name: impl Into<SharedString>, size: u64) -> Self {
        Self {
            name: name.into(),
            size,
            bytes: Vec::new(),
            image: None,
        }
    }
}

/// One file in the composer tray.
#[derive(Clone)]
pub struct Upload {
    pub id: SharedString,
    pub name: SharedString,
    pub size: u64,
    pub source: UploadSource,
    pub status: AttachmentStatus,
    /// Added while offline: it waits on this computer and uploads when
    /// the connection is back, or with its post from the outbox (#194).
    pub queued: bool,
}

impl Upload {
    /// An upload for a file on disk; the size comes from its metadata.
    pub fn from_path(id: impl Into<SharedString>, path: PathBuf) -> Self {
        let name: SharedString = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| t!("attachments-file").to_string())
            .into();
        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        decoded_images::file_attached(&path);
        Self {
            id: id.into(),
            name,
            size,
            source: UploadSource::Path(path),
            status: AttachmentStatus::Uploading(0.),
            queued: false,
        }
    }

    /// An upload for a pasted image.
    pub fn from_image(id: impl Into<SharedString>, image: Arc<Image>) -> Self {
        let size = image.bytes.len() as u64;
        // A bitmap goes up as a PNG: `UploadSource::compressed`.
        let format = match image.format {
            ImageFormat::Bmp => ImageFormat::Png,
            format => format,
        };
        Self {
            id: id.into(),
            name: pasted_image_name(format, &crate::clock::now()),
            size,
            source: UploadSource::Image(image),
            status: AttachmentStatus::Uploading(0.),
            queued: false,
        }
    }

    /// An upload for whichever kind of file `source` is.
    pub fn from_source(id: impl Into<SharedString>, source: UploadSource) -> Self {
        match source {
            UploadSource::Path(path) => Self::from_path(id, path),
            UploadSource::Image(image) => Self::from_image(id, image),
            UploadSource::Picked(file) => Self::from_picked(id, file),
        }
    }

    /// An upload for a file the browser handed over.
    fn from_picked(id: impl Into<SharedString>, file: Arc<PickedFile>) -> Self {
        Self {
            id: id.into(),
            name: file.name.clone(),
            size: file.size,
            source: UploadSource::Picked(file),
            status: AttachmentStatus::Uploading(0.),
            queued: false,
        }
    }

    /// A finished upload with a known size, for fixtures and received files.
    pub fn ready(mut self, size: u64) -> Self {
        self.size = size;
        self.status = AttachmentStatus::Ready;
        self
    }

    /// Marks it queued while offline, for fixtures.
    pub fn queued(mut self) -> Self {
        self.status = AttachmentStatus::Ready;
        self.queued = true;
        self
    }

    /// The image to show as a thumbnail, when the file is one.
    pub fn image(&self) -> Option<ImageSource> {
        picture(&self.name, &self.source, Fit::Chip)
    }

    /// The file for the lightbox: the whole picture for an image, and a
    /// card with its type's icon for a file Matty cannot draw.
    fn lightbox_image(&self, theme: &UiTheme) -> LightboxImage {
        self.lightbox_picture()
            .unwrap_or_else(|| icon_card(self.icon(), self.name.clone(), theme))
            .caption(self.meta())
    }

    /// The whole picture when the image source is available locally.
    fn lightbox_picture(&self) -> Option<LightboxImage> {
        let full = picture(&self.name, &self.source, Fit::Full)?;
        Some(LightboxImage::new(full, self.name.clone()))
    }

    /// Only probe the picture on screen. Opening a path can block on a
    /// network drive and some image decoders read more than the header.
    fn measure_preview(
        &self,
        lightbox: &Entity<LightboxState>,
        cx: &mut App,
    ) -> Option<gpui_kit::Task<()>> {
        let state = lightbox.read(cx);
        let index = state.index();
        // Cards and pictures visited earlier already have a size.
        if state.current()?.size.is_some() || extension(&self.name) == "svg" {
            return None;
        }
        let source = self.source.clone();
        let icon = self.icon();
        let read = cx
            .background_executor()
            .spawn(async move { source.dimensions() });
        let lightbox = lightbox.downgrade();
        Some(cx.spawn(async move |cx| {
            let size = read.await;
            lightbox
                .update(cx, |state, cx| {
                    if state.index() != index {
                        return;
                    }
                    let mut images = state.images().to_vec();
                    let Some(image) = images.get_mut(index) else {
                        return;
                    };
                    match size {
                        // In place, so a zoom or pan the user made while
                        // the size was being read stays.
                        Some((width, height)) => {
                            *image = image.clone().dimensions(width, height);
                            state.replace_images(images, cx);
                        }
                        // The card opens fitted, whatever was zoomed before.
                        None => {
                            *image = icon_card(icon, image.name.clone(), UiTheme::read(cx))
                                .caption(image.caption.clone().unwrap_or_default());
                            state.set_images(images, index, cx);
                        }
                    }
                })
                .ok();
        }))
    }

    /// The chip's second line: "PDF · 2.4 MB", or "Queued · 2.4 MB" while
    /// it waits for the connection.
    pub fn meta(&self) -> SharedString {
        let kind = if self.queued {
            t!("attachments-queued").to_string()
        } else {
            kind(&self.name)
        };
        // What a bitmap weighs here says nothing about what goes up.
        if self.source.is_bitmap() {
            return kind.into();
        }
        format!("{kind} · {}", format_size(self.size)).into()
    }

    /// The file-type icon for a card.
    pub fn icon(&self) -> LucideIcon {
        icon_for(&self.name)
    }

    /// Whether the post can go: the file is on the server, or queued to
    /// upload with it.
    pub fn is_ready(&self) -> bool {
        self.status == AttachmentStatus::Ready
    }
    /// Its tray chip: a thumbnail for an image, a card for anything else,
    /// with remove, and Retry once it failed. `prefix` keeps element ids
    /// apart between trays.
    pub fn chip(
        &self,
        prefix: &str,
        on_remove: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
        on_retry: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Attachment {
        let mut chip = Attachment::new(id!("{prefix}.{}", self.id), self.name.clone())
            .meta(self.meta())
            .icon(self.icon())
            .status(self.status)
            .on_remove(on_remove);
        if let Some(image) = self.image() {
            chip = chip.image(image);
        }
        if self.status == AttachmentStatus::Failed {
            chip = chip.on_retry(on_retry);
        }
        chip
    }
}

/// Opens the file picker (the browser's on the web) and hands what was
/// picked to `then` on `V`. Says so when the system has none to show.
pub(crate) fn pick_files<V: crate::surface::PostHost>(
    window: &mut Window,
    cx: &mut gpui_kit::Context<V>,
    then: fn(&mut V, Vec<UploadSource>, &mut gpui_kit::Context<V>),
) {
    #[cfg(any(target_family = "wasm", target_os = "ios"))]
    {
        let picked = pick_sources(true);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(files) = picked.recv().await {
                this.update(cx, |this, cx| then(this, files, cx)).ok();
            }
        })
        .detach();
    }
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let picked = dialog_answer(receiver, crate::main_window::say_error, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(paths) = picked.await {
                let files = paths.into_iter().map(UploadSource::Path).collect();
                this.update(cx, |this, cx| then(this, files, cx)).ok();
            }
        })
        .detach();
    }
}

/// What pressing Send does with the tray as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendGate {
    /// Everything is on the server: send.
    Now,
    /// Files are still uploading: send once they finish.
    Wait,
    /// Nothing to send, or a file failed: stay put.
    Blocked,
}

/// A composer's files on their way into a post (PLAN §4.3, #149): the
/// chips, the size and count rules that keep a file out before it uploads,
/// the line saying why, and a send waiting for uploads to finish.
pub struct UploadTray {
    prefix: &'static str,
    uploads: Vec<Upload>,
    max_file_size: u64,
    notice: Option<SharedString>,
    queued: bool,
}

impl UploadTray {
    /// An empty tray; `prefix` keeps its upload ids apart from other trays'.
    pub fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            uploads: Vec::new(),
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            notice: None,
            queued: false,
        }
    }

    /// The files in the tray, in the order they were added.
    pub fn uploads(&self) -> &[Upload] {
        &self.uploads
    }

    pub fn is_empty(&self) -> bool {
        self.uploads.is_empty()
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.uploads.iter().any(|upload| upload.id == id)
    }

    /// Open immediately. The subscription owns the current read, so
    /// replacing this preview also cancels its pending lightbox update.
    pub(crate) fn preview<V: 'static>(
        &self,
        index: usize,
        lightbox: &Entity<LightboxState>,
        tray: fn(&V) -> &Self,
        cx: &mut Context<V>,
    ) -> gpui_kit::Subscription {
        let theme = UiTheme::read(cx);
        let images: Vec<_> = self
            .uploads
            .iter()
            .map(|upload| upload.lightbox_image(theme))
            .collect();
        lightbox.update(cx, |state, cx| state.set_images(images, index, cx));
        let mut pending = self
            .uploads
            .get(index)
            .and_then(|upload| upload.measure_preview(lightbox, cx));
        // The tray can change while the lightbox is open. Follow the
        // original file ids without keeping every upload's bytes alive.
        let ids: Vec<_> = self
            .uploads
            .iter()
            .map(|upload| upload.id.clone())
            .collect();
        cx.subscribe(
            lightbox,
            move |view, lightbox, event: &LightboxEvent, cx| {
                let LightboxEvent::Change(index) = event;
                if *index != lightbox.read(cx).index() {
                    return;
                }
                drop(pending.take());
                pending = ids
                    .get(*index)
                    .and_then(|id| tray(view).uploads.iter().find(|upload| &upload.id == id))
                    .and_then(|upload| upload.measure_preview(&lightbox, cx));
                cx.notify();
            },
        )
    }

    /// The server's `MaxFileSize`.
    pub fn set_max_file_size(&mut self, bytes: u64) {
        self.max_file_size = bytes;
        #[cfg(target_family = "wasm")]
        crate::web_files::allow_up_to(bytes);
    }

    /// Why files were left out, or why a waiting send did not go.
    pub fn notice(&self) -> Option<&SharedString> {
        self.notice.as_ref()
    }

    /// Whether a send is waiting for uploads to finish.
    pub fn is_queued(&self) -> bool {
        self.queued
    }

    /// Refuses every file: the server turned attachments off.
    pub fn refuse_all(&mut self) {
        self.notice = Some(t!("attachments-off"));
    }

    /// Adds picked, dropped or pasted files, refusing any over the size
    /// limit and any past the tenth. Returns the ones to upload.
    pub fn add(&mut self, sources: impl IntoIterator<Item = UploadSource>) -> Vec<Upload> {
        let files = sources
            .into_iter()
            .map(|source| Upload::from_source("", source))
            .collect();
        self.admit(files)
    }

    /// [`Self::add`] for files whose name and size are known; each
    /// accepted one gets an id of its own.
    pub fn admit(&mut self, files: Vec<Upload>) -> Vec<Upload> {
        let mut too_big: Vec<&Upload> = Vec::new();
        let mut too_many: Vec<&Upload> = Vec::new();
        // Empty files still go, as in the webapp, with a word about them.
        let mut empty: Vec<&Upload> = Vec::new();
        let mut accepted = Vec::new();
        // A bitmap's size as a PNG isn't known yet, and is far smaller.
        let sizes = files.iter().map(|file| match file.source.is_bitmap() {
            true => file.size.min(self.max_file_size),
            false => file.size,
        });
        let verdicts = admit(sizes, self.uploads.len(), self.max_file_size);
        for (file, verdict) in files.iter().zip(verdicts) {
            match verdict {
                Err(Refusal::TooBig) => too_big.push(file),
                Err(Refusal::TooMany) => too_many.push(file),
                Ok(()) => {
                    if file.size == 0 {
                        empty.push(file);
                    }
                    let mut upload = file.clone();
                    upload.id = self.next_id();
                    upload.status = AttachmentStatus::Uploading(0.);
                    upload.queued = false;
                    self.uploads.push(upload.clone());
                    accepted.push(upload);
                }
            }
        }
        let limit = format_size(self.max_file_size);
        let size = match too_big.as_slice() {
            [] => None,
            [file] => Some(t!(
                "attachments-too-big-one",
                name = file.name.to_string(),
                size = format_size(file.size),
                limit = limit.clone()
            )),
            files => Some(t!(
                "attachments-too-big-many",
                count = files.len(),
                limit = limit.clone()
            )),
        };
        let count = match too_many.as_slice() {
            [] => None,
            [file] => Some(t!(
                "attachments-too-many-one",
                name = file.name.to_string(),
                max = MAX_FILE_COUNT
            )),
            files => Some(t!(
                "attachments-too-many-many",
                count = files.len(),
                max = MAX_FILE_COUNT
            )),
        };
        let empty = match empty.as_slice() {
            [] => None,
            [file] => Some(t!("attachments-empty-one", name = file.name.to_string())),
            files => Some(t!("attachments-empty-many", count = files.len())),
        };
        let notes: Vec<SharedString> = [size, count, empty].into_iter().flatten().collect();
        self.notice = (!notes.is_empty()).then(|| notes.join(" ").into());
        accepted
    }

    /// An id no other tray gives out: every window's uploads go through
    /// one sync engine, which knows them by id.
    fn next_id(&self) -> SharedString {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LAST: AtomicUsize = AtomicUsize::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{}-{number}", self.prefix).into()
    }

    /// Records sync's progress for a file. True when a waiting send is
    /// now due.
    pub fn set_status(&mut self, id: &str, status: AttachmentStatus) -> bool {
        let Some(upload) = self.uploads.iter_mut().find(|upload| upload.id == id) else {
            return false;
        };
        upload.status = status;
        upload.queued = false;
        self.settle()
    }

    /// Sync is offline: the file waits here and goes with the post through
    /// the outbox, or uploads when the connection is back (#194). True
    /// when a waiting send is now due.
    pub fn set_queued(&mut self, id: &str) -> bool {
        let Some(upload) = self.uploads.iter_mut().find(|upload| upload.id == id) else {
            return false;
        };
        upload.status = AttachmentStatus::Ready;
        upload.queued = true;
        self.settle()
    }

    /// Whether any file waits for the connection.
    pub fn has_queued(&self) -> bool {
        self.uploads.iter().any(|upload| upload.queued)
    }

    /// Whether the file `id` can be renamed: one added here, not a file
    /// already on the server that a saved draft brought back.
    pub fn renamable(&self, id: &str) -> bool {
        id.strip_prefix(self.prefix)
            .is_some_and(|rest| rest.starts_with('-'))
    }

    /// Gives the file `id` a new name, in its place, as a new upload of the
    /// same file (the server names a file when it is uploaded). Returns it
    /// to upload.
    pub fn rename(&mut self, id: &str, name: SharedString) -> Option<Upload> {
        let next = self.next_id();
        let upload = self.uploads.iter_mut().find(|upload| upload.id == id)?;
        upload.id = next;
        upload.name = name;
        upload.status = AttachmentStatus::Uploading(0.);
        upload.queued = false;
        Some(upload.clone())
    }

    /// Where the file `id` is among the files: its index and how many
    /// there are.
    pub fn place(&self, id: &str) -> Option<(usize, usize)> {
        let at = self.uploads.iter().position(|upload| upload.id == id)?;
        Some((at, self.uploads.len()))
    }

    /// Moves the file `id` one place earlier or later (#1766), so files
    /// go in the order the user wants; returns where it is now.
    pub fn move_upload(&mut self, id: &str, earlier: bool) -> Option<(usize, usize)> {
        let (at, count) = self.place(id)?;
        let to = if earlier {
            at.checked_sub(1)?
        } else {
            Some(at + 1).filter(|to| *to < count)?
        };
        self.uploads.swap(at, to);
        Some((to, count))
    }

    /// Takes a file out of the tray. True when a waiting send is now due.
    pub fn remove(&mut self, id: &str) -> bool {
        self.uploads.retain(|upload| upload.id != id);
        self.notice = None;
        self.settle()
    }

    /// What Send should do now, given whether the draft has text.
    pub fn gate(&self, has_text: bool) -> SendGate {
        if self
            .uploads
            .iter()
            .any(|upload| upload.status == AttachmentStatus::Failed)
            || (!has_text && self.uploads.is_empty())
        {
            SendGate::Blocked
        } else if self.uploads.iter().all(Upload::is_ready) {
            SendGate::Now
        } else {
            SendGate::Wait
        }
    }

    /// Send was pressed: answers like [`Self::gate`], and a send that has
    /// to wait is remembered until the uploads finish.
    pub fn request_send(&mut self, has_text: bool) -> SendGate {
        let gate = self.gate(has_text);
        if gate == SendGate::Wait {
            self.queued = true;
            self.notice = None;
        }
        gate
    }

    /// Empties the tray into a post.
    pub fn take(&mut self) -> Vec<Upload> {
        self.queued = false;
        self.notice = None;
        std::mem::take(&mut self.uploads)
    }

    /// Puts fixtures in the tray as they are, for preview.
    pub fn extend(&mut self, uploads: impl IntoIterator<Item = Upload>) {
        self.uploads.extend(uploads);
    }

    /// A waiting send goes once every file is up, and is dropped with a
    /// word when one fails.
    fn settle(&mut self) -> bool {
        if !self.queued {
            return false;
        }
        let gate = self.gate(true);
        self.queued = gate == SendGate::Wait;
        if gate == SendGate::Blocked {
            self.notice = Some(t!("attachments-upload-failed"));
        }
        gate == SendGate::Now
    }
}

/// Where a file added while offline is read from when it uploads later
/// (#194): a picked or dropped file stays where it is, and a pasted image
/// is written to a folder of its own in `dir`, the account's
/// [`matty_sync::outbox_dir`], under its name, as is a file picked in the
/// browser. The file uploads under the name it has on disk, so one the user
/// renamed is copied there too.
pub fn keep_for_outbox(
    dir: Option<&Path>,
    id: &str,
    name: &str,
    source: &UploadSource,
) -> std::io::Result<PathBuf> {
    if let UploadSource::Path(path) = source
        && path.file_name().is_some_and(|own| own == name)
    {
        return Ok(path.clone());
    }
    let (source, name) = source.clone().compressed(name.to_owned());
    // A browser has no folder to keep it in.
    let dir = kept_in(dir.ok_or(std::io::ErrorKind::Unsupported)?, id);
    std::fs::create_dir_all(&dir)?;
    let kept = dir.join(name);
    match source {
        UploadSource::Path(path) => std::fs::copy(path, &kept).map(drop)?,
        UploadSource::Image(image) => std::fs::write(&kept, &image.bytes)?,
        UploadSource::Picked(file) => std::fs::write(&kept, &file.bytes)?,
    }
    Ok(kept)
}

/// Deletes the copy [`keep_for_outbox`] made of the tray file `id`, if any:
/// the file left the tray, or uploads from where it came from.
pub fn drop_kept(dir: Option<&Path>, id: &str) {
    if let Some(dir) = dir {
        // Most files have no copy.
        std::fs::remove_dir_all(kept_in(dir, id)).ok();
    }
}

/// The folder in `dir` for the tray file `id`. Tray ids start again with
/// each run, so the run is part of its name.
fn kept_in(dir: &Path, id: &str) -> PathBuf {
    static RUN: std::sync::LazyLock<u128> = std::sync::LazyLock::new(|| {
        web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map(|since| since.as_nanos())
            .unwrap_or_default()
    });
    dir.join(format!("{id}-{}", *RUN))
}

/// A file on a posted message (PLAN §4.6 Files).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostFile {
    pub id: SharedString,
    pub name: SharedString,
    pub size: u64,
    /// Where the bytes are when the file is an image, for its thumbnail
    /// and the lightbox; sync fills it as thumbnails arrive.
    pub preview: Option<UploadSource>,
    /// Pixel size from the server's file metadata, for sizing the image
    /// thumbnail before it loads; 0 when unknown or not an image.
    pub width: u32,
    pub height: u32,
    /// The image could not be had: the server sent neither a preview nor
    /// the file, so the tile says so rather than staying blank.
    pub missing: bool,
}

impl PostFile {
    /// A posted file from the server's file metadata; sync fills its
    /// thumbnail later.
    pub fn from_info(file: &matty_api::models::FileInfo) -> Self {
        Self {
            id: file.id.clone().into(),
            name: file.name.clone().into(),
            size: u64::try_from(file.size).unwrap_or(0),
            preview: None,
            width: u32::try_from(file.width).unwrap_or(0),
            height: u32::try_from(file.height).unwrap_or(0),
            missing: false,
        }
    }

    /// The posted form of a tray upload.
    pub fn from_upload(upload: Upload) -> Self {
        let preview = is_image(&upload.name).then_some(upload.source);
        Self {
            id: upload.id,
            name: upload.name,
            size: upload.size,
            preview,
            width: 0,
            height: 0,
            missing: false,
        }
    }

    /// The image to show, when the file is one with bytes at hand.
    pub fn image(&self) -> Option<ImageSource> {
        self.preview
            .as_ref()
            .and_then(|source| picture(&self.name, source, Fit::Tile))
    }

    /// How the file shows under its post: an image thumbnail, an image
    /// whose thumbnail has not arrived yet (#105), or a file card.
    pub fn shown_as(&self) -> Shown {
        // Bytes that came but would not decode show as missing too, once
        // there is nothing else to try.
        if let Some(UploadSource::Image(image)) = &self.preview {
            use crate::decoded_images::{Decoded, decoded};
            match decoded(image, Fit::Tile) {
                Decoded::Fine => {}
                Decoded::FallingBack if !self.missing => {}
                Decoded::FallingBack | Decoded::Failed => return Shown::Missing,
            }
        }
        match self.image() {
            Some(image) => Shown::Image(image),
            None if self.missing && is_image(&self.name) => Shown::Missing,
            None if self.preview.is_none() && is_image(&self.name) => Shown::Loading,
            None => Shown::Card,
        }
    }

    /// "PDF · 2.4 MB".
    pub fn meta(&self) -> SharedString {
        format!("{} · {}", kind(&self.name), format_size(self.size)).into()
    }
}

/// Where a posted file's download is (#151), shown on its card.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDownload {
    /// Arriving: bytes so far, and the size when known.
    Downloading { received: u64, total: Option<u64> },
    /// Saved here; clicking the card opens this copy.
    Saved(PathBuf),
    /// Did not save; clicking the card tries again.
    Failed,
}

impl FileDownload {
    /// The card's second line for this state, in place of its kind and size:
    /// "Downloading… 42%", "Downloaded · PDF · 2.4 MB" or "Download failed ·
    /// Click to retry".
    pub fn meta(&self, file: &PostFile) -> SharedString {
        match self {
            Self::Downloading {
                received,
                total: Some(total),
            } if *total > 0 => {
                let percent = (received.saturating_mul(100) / total).min(100);
                t!("attachments-downloading-percent", percent = percent)
            }
            Self::Downloading { received, .. } => {
                t!(
                    "attachments-downloading-size",
                    size = format_size(*received)
                )
            }
            Self::Saved(_) => t!("attachments-downloaded", meta = file.meta().to_string()),
            Self::Failed => t!("attachments-download-failed"),
        }
    }

    /// The card's icon: a check once saved, an alert on failure, and the
    /// file's own icon while it arrives.
    pub fn icon(&self, name: &str) -> LucideIcon {
        match self {
            Self::Downloading { .. } => icon_for(name),
            Self::Saved(_) => LucideIcon::CircleCheck,
            Self::Failed => LucideIcon::CircleExclamationPoint,
        }
    }
}

/// Every download this run, by file id, for the cards to show (#151).
#[derive(Default)]
pub struct Downloads(pub std::collections::HashMap<SharedString, FileDownload>);

impl gpui_kit::Global for Downloads {}

impl Downloads {
    /// Where `file_id`'s download is, if it has one.
    pub fn get<'a>(cx: &'a App, file_id: &str) -> Option<&'a FileDownload> {
        cx.try_global::<Self>()?.0.get(file_id)
    }

    /// Records where `file_id`'s download is.
    pub fn set(cx: &mut App, file_id: SharedString, state: FileDownload) {
        cx.default_global::<Self>().0.insert(file_id, state);
    }
}

/// Downloads started by Download all: saved without opening, since one
/// press would otherwise open every file of the post.
#[derive(Default)]
pub struct QuietDownloads(std::collections::HashSet<SharedString>);

impl gpui_kit::Global for QuietDownloads {}

impl QuietDownloads {
    /// Saves `file_id` without opening it once it arrives.
    pub fn mark(cx: &mut App, file_id: SharedString) {
        cx.default_global::<Self>().0.insert(file_id);
    }

    /// Whether `file_id` was marked, forgetting the mark.
    pub fn take(cx: &mut App, file_id: &str) -> bool {
        cx.default_global::<Self>().0.remove(file_id)
    }
}

/// How many downloads the header's list keeps.
const RECENT_DOWNLOADS: usize = 50;

/// The files downloaded this run, newest first, as (file id, name): the
/// header's Downloads list, as the Mattermost desktop app's.
#[derive(Default)]
pub struct RecentDownloads(pub Vec<(SharedString, SharedString)>);

impl gpui_kit::Global for RecentDownloads {}

impl RecentDownloads {
    /// `file_id` started downloading: it goes to the top of the list.
    pub fn started(cx: &mut App, file_id: SharedString, name: SharedString) {
        let list = &mut cx.default_global::<Self>().0;
        list.retain(|(id, _)| *id != file_id);
        list.insert(0, (file_id, name));
        list.truncate(RECENT_DOWNLOADS);
    }

    /// The list with where each download is.
    pub fn list(cx: &App) -> Vec<(SharedString, SharedString, FileDownload)> {
        let Some(recent) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        recent
            .0
            .iter()
            .filter_map(|(id, name)| {
                let state = Downloads::get(cx, id)?.clone();
                Some((id.clone(), name.clone(), state))
            })
            .collect()
    }

    /// Clear all: forgets the finished and failed ones; those still
    /// arriving stay.
    pub fn clear(cx: &mut App) {
        let arriving: std::collections::HashSet<SharedString> = Self::list(cx)
            .into_iter()
            .filter(|(_, _, state)| matches!(state, FileDownload::Downloading { .. }))
            .map(|(id, _, _)| id)
            .collect();
        cx.default_global::<Self>()
            .0
            .retain(|(id, _)| arriving.contains(id));
    }
}

/// How a post's file shows; see [`PostFile::shown_as`].
#[derive(Clone)]
pub enum Shown {
    Image(ImageSource),
    /// An image whose thumbnail sync has not fetched yet: a tile of the
    /// image's size holds its place, so the transcript does not jump when
    /// it arrives.
    Loading,
    /// An image that could not be loaded or decoded: a card that says so
    /// and opens the file, instead of a blank tile.
    Missing,
    Card,
}

/// A source that is still loading: the attachment tile shows its muted
/// fill until the post's thumbnail replaces it.
fn loading_image() -> ImageSource {
    ImageSource::Custom(Arc::new(|_, _| None))
}

/// A file's card: its name, kind and size or where its download is.
fn file_card(id: ElementId, file: &PostFile, missing: bool, cx: &App) -> Attachment {
    let download = Downloads::get(cx, &file.id);
    Attachment::new(id, file.name.clone())
        .meta(download.map_or_else(
            || {
                if missing {
                    t!(
                        "attachments-image-unavailable",
                        meta = file.meta().to_string()
                    )
                } else {
                    file.meta()
                }
            },
            |state| state.meta(file),
        ))
        .icon(download.map_or_else(
            || {
                if missing {
                    LucideIcon::ImageOff
                } else {
                    icon_for(&file.name)
                }
            },
            |state| state.icon(&file.name),
        ))
}

/// A file in a list of files, as the web app's channel files and file
/// search show them: a card, with an image's thumbnail in place of its
/// icon. `on_open` runs on a click: the lightbox for a loaded image, else
/// open or download.
pub fn listed_file(
    id: ElementId,
    file: &PostFile,
    on_image: impl Fn(&mut Window, &mut App) + 'static,
    on_file: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Attachment {
    match file.shown_as() {
        Shown::Image(image) => {
            file_card(id, file, false, cx)
                .thumbnail(image)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_image(window, cx)
                })
        }
        shown => {
            let file_id = file.id.clone();
            file_card(id, file, matches!(shown, Shown::Missing), cx).on_click(
                move |_, window, cx| {
                    cx.stop_propagation();
                    on_file(file_id.clone(), window, cx)
                },
            )
        }
    }
}

type ImageHandler = dyn Fn(usize, &mut Window, &mut App);
pub(crate) type FileHandler = dyn Fn(SharedString, &mut Window, &mut App);

/// What a right-click on one of a post's files does: the file's id and
/// where the pointer was.
pub type FileMenu = dyn Fn(SharedString, gpui_kit::Point<gpui_kit::Pixels>, &mut Window, &mut App);

/// A post's files under its text: image thumbnails first, then cards.
/// `on_image` gets the index among the images, for a lightbox; `on_file`
/// gets a card's file id, to open or download it; `on_menu` is for a
/// right-click on either.
pub fn post_files(
    prefix: &str,
    files: &[PostFile],
    on_image: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_file: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    on_menu: Option<Rc<FileMenu>>,
    on_download: Option<Rc<FileHandler>>,
    cx: &App,
) -> gpui_kit::Div {
    let with_menu = |attachment: Attachment, file_id: &SharedString| match &on_menu {
        Some(menu) => {
            let (menu, file_id) = (menu.clone(), file_id.clone());
            attachment.on_secondary_click(move |event, window, cx| {
                menu(file_id.clone(), event.position, window, cx)
            })
        }
        None => attachment,
    };
    let on_image: Rc<ImageHandler> = Rc::new(on_image);
    let on_file: Rc<FileHandler> = Rc::new(on_file);
    let mut images = Vec::new();
    let mut cards = Vec::new();
    let mut loaded = 0;
    // A phone's message column is narrower than gpuicn's 360px default box;
    // the strip would otherwise run off the screen's edge.
    let phone_box = {
        let theme = UiTheme::read(cx);
        (theme.space(64.), theme.space(60.))
    };
    let sized = |attachment: Attachment| {
        if gpui_kit::is_mobile() {
            attachment.max_size(phone_box.0, phone_box.1)
        } else {
            attachment
        }
    };
    for file in files {
        let id = id!("{prefix}.file.{}", file.id);
        match file.shown_as() {
            // Not in the lightbox until its thumbnail arrives, so it takes
            // no lightbox index and opens nothing.
            Shown::Loading => images.push(sized(
                Attachment::new(id, file.name.clone())
                    .image(loading_image())
                    .dimensions(file.width, file.height),
            )),
            Shown::Image(image) => {
                let index = loaded;
                loaded += 1;
                let open = on_image.clone();
                images.push(with_menu(
                    sized(Attachment::new(id, file.name.clone()))
                        .image(image)
                        .dimensions(file.width, file.height)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            open(index, window, cx)
                        }),
                    &file.id,
                ));
            }
            shown @ (Shown::Card | Shown::Missing) => {
                let file_id = file.id.clone();
                let open = on_file.clone();
                let mut card = file_card(id, file, matches!(shown, Shown::Missing), cx).on_click(
                    move |_, window, cx| {
                        cx.stop_propagation();
                        open(file_id.clone(), window, cx)
                    },
                );
                // A card whose click previews the file (a PDF in the
                // viewer) keeps Download a click away.
                if let Some(download) = on_download
                    .clone()
                    .filter(|_| crate::pdf_viewer::opens(&file.name, file.size))
                {
                    let file_id = file.id.clone();
                    card = card.action(
                        LucideIcon::Download,
                        t!("chan-download"),
                        move |_, window, cx| download(file_id.clone(), window, cx),
                    );
                }
                cards.push(with_menu(card, &file.id));
            }
        }
    }
    let theme = UiTheme::read(cx);
    col(theme, 2.)
        .children((!images.is_empty()).then(|| {
            // Leave room for the gap between a pair of thumbnails.
            let fraction = if images.len() > 1 { 0.47 } else { 1. };
            attachment_group(
                id!("{prefix}.images"),
                images
                    .into_iter()
                    .map(|image| image.max_w(gpui_kit::relative(fraction))),
                cx,
            )
            .flex_wrap()
            .restrict_scroll_to_axis()
            // The strip has scrolled by now; a sideways swipe stops here
            // rather than also nudging the message list (#623).
            .on_scroll(|event, window, cx| {
                if horizontal_swipe(event.delta.pixel_delta(window.line_height())) {
                    cx.stop_propagation();
                }
            })
        }))
        .children((!cards.is_empty()).then(|| {
            // Cards that don't fit beside each other go on the next line.
            attachment_group(id!("{prefix}.cards"), cards, cx)
                .flex_wrap()
                .restrict_scroll_to_axis()
        }))
}

/// Whether a scroll goes mostly sideways, as a swipe along an image strip.
fn horizontal_swipe(delta: gpui_kit::Point<gpui_kit::Pixels>) -> bool {
    delta.x.abs() > delta.y.abs()
}

/// The tray above a composer: the chips, then one `meta` line saying why a
/// file was left out or a send did not go (`destructive`, with an icon), or
/// that a send waits for the uploads (DESIGN.md §4 Composer attachments).
/// None when there is nothing to show.
pub fn upload_tray(
    prefix: &str,
    tray: &UploadTray,
    chips: Vec<Attachment>,
    cx: &App,
) -> Option<gpui_kit::Div> {
    let theme = UiTheme::read(cx).clone();
    let line = |icon: gpui_kit::AnyElement, text: SharedString, color| {
        div()
            .flex()
            .items_start()
            .gap(theme.space(2.))
            .text(style::META, color, &theme)
            .child(div().flex_shrink_0().mt(theme.space(0.5)).child(icon))
            .child(div().fill_w().child(text))
    };
    let notice = tray.notice().cloned().map(|notice| {
        line(
            glyph(
                LucideIcon::CircleExclamationPoint,
                14.,
                theme.colors.destructive,
                &theme,
            )
            .into_any_element(),
            notice,
            theme.colors.destructive,
        )
    });
    let waiting = tray.is_queued().then(|| {
        line(
            Spinner::new(id!("{prefix}.waiting.spinner"))
                .label(t!("attachments-waiting"))
                .size(gpui_kit::px(14.))
                .into_any_element(),
            t!("attachments-sends-when-done"),
            theme.colors.muted_foreground,
        )
    });
    let offline = tray.has_queued().then(|| {
        line(
            muted_icon(LucideIcon::CloudOff, 14., &theme).into_any_element(),
            t!("attachments-queued-offline"),
            theme.colors.muted_foreground,
        )
    });
    if chips.is_empty() && notice.is_none() {
        return None;
    }
    Some(
        col(&theme, 2.)
            .pb(theme.space(2.))
            .children(
                (!chips.is_empty()).then(|| attachment_group(id!("{prefix}.uploads"), chips, cx)),
            )
            .children(notice)
            .children(offline)
            .children(waiting),
    )
}

/// What a drop region shows over itself while files are dragged across it
/// (#150): gpuicn's empty state, dashed in `ring` on the `accent` tint,
/// saying where the files go. It is in the tree only while something is
/// dragged, and shows only while files are over the region; `forced`
/// shows it regardless, for preview.
pub fn drop_overlay(
    id: &str,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    forced: bool,
    cx: &App,
) -> Option<gpui_kit::AnyElement> {
    let has_files = || cx.has_active_drag() && !cx.is_dragging::<DraggedText>();
    if !forced && !has_files() {
        return None;
    }
    let theme = UiTheme::read(cx);
    let card = style::empty_state(LucideIcon::Upload, title, description, cx)
        .size_full()
        .border_2()
        .border_color(theme.colors.ring)
        .bg(theme.colors.accent);
    let overlay = div()
        .id(ElementId::Name(id.to_owned().into()))
        .debug_selector(|| "drop-overlay".into())
        .absolute()
        .inset_0()
        .p(theme.space(3.))
        .bg(theme.colors.background.opacity(0.85))
        .child(card);
    Some(if forced {
        overlay.into_any_element()
    } else {
        overlay
            .opacity(0.)
            .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(1.))
            .into_any_element()
    })
}

/// "Drop to upload to #general", or to a conversation by its name.
pub fn drop_title(channel: &str, direct: bool) -> String {
    if direct {
        t!(
            "attachments-drop-conversation",
            channel = channel.to_string()
        )
        .to_string()
    } else {
        t!("attachments-drop-channel", channel = channel.to_string()).to_string()
    }
}

/// The widest the server's previews are, in pixels.
const PREVIEW_WIDTH: f32 = 1920.;

/// Has the picture in an open lightbox decoded for the size it is drawn at
/// now, zoom included. Returns whether that is wider than the server's
/// preview of it, so only the file itself is sharp.
pub fn sharpen_lightbox(lightbox: &Entity<LightboxState>, window: &Window, cx: &App) -> bool {
    let state = lightbox.read(cx);
    let (Some(image), Some(drawn)) = (state.current(), state.drawn_size(state.index())) else {
        return false;
    };
    let scale = window.scale_factor();
    let (width, height) = (
        f32::from(drawn.width) * scale,
        f32::from(drawn.height) * scale,
    );
    decoded_images::draw_at(&image.source, width.max(height));
    outgrows_preview(image.size.map(|size| f32::from(size.width)), width)
}

/// Whether a picture `natural` pixels wide, drawn `drawn` pixels wide,
/// needs more than the server's preview.
fn outgrows_preview(natural: Option<f32>, drawn: f32) -> bool {
    natural.is_some_and(|natural| natural > PREVIEW_WIDTH) && drawn > PREVIEW_WIDTH
}

/// Whether `MATTY_PREVIEW=drop` asks for the drop overlay, for screenshots.
pub fn preview_drop() -> bool {
    crate::preview::preview_is("drop")
}

/// The picture in `source` for drawing at `fit`, when it is one.
fn picture(name: &str, source: &UploadSource, fit: Fit) -> Option<ImageSource> {
    match source {
        UploadSource::Image(image) => Some(decoded_images::source(image, fit)),
        // A draft's file restored from the server has no path here.
        UploadSource::Path(path) if is_image(name) && !path.as_os_str().is_empty() => {
            // SVGs are drawn by GPUI's renderer at their own size.
            Some(if extension(name) == "svg" {
                ImageSource::from(path.clone())
            } else {
                decoded_images::file_source(path, fit)
            })
        }
        UploadSource::Path(_) => None,
        UploadSource::Picked(file) => file
            .image
            .as_ref()
            .map(|image| decoded_images::source(image, fit)),
    }
}

/// What the lightbox shows for a file Matty cannot draw, such as a movie
/// or an archive: its type's icon on a card. The lightbox takes pictures
/// only, so the card is one.
fn icon_card(icon: LucideIcon, name: SharedString, theme: &UiTheme) -> LightboxImage {
    use crate::style::palette::css_hex as hex;
    const WIDTH: u32 = 480;
    const HEIGHT: u32 = 320;
    const ICON: u32 = 96;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}"><rect width="{WIDTH}" height="{HEIGHT}" rx="12" fill="{}"/><g color="{}" transform="translate({} {}) scale({})">{}</g></svg>"#, // i18n-ignore: markup
        hex(theme.colors.card),
        hex(theme.colors.muted_foreground),
        (WIDTH - ICON) / 2,
        (HEIGHT - ICON) / 2,
        ICON / 24,
        String::from_utf8_lossy(icon.svg_bytes()),
    );
    // An image's id comes from its bytes, so GPUI keeps one per icon.
    let card = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
    LightboxImage::new(ImageSource::Image(card), name).dimensions(WIDTH, HEIGHT)
}

/// A PNG held in memory, for pasted images and fixtures.
pub fn png(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Whether SVG files show as pictures: the server's `EnableSVGs`, which
/// admins turn off to keep SVGs from drawing. Off until the server says.
static SVGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets whether SVG files show as pictures (`EnableSVGs`).
pub fn allow_svgs(allowed: bool) {
    SVGS.store(allowed, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the name ends in an image extension the app can decode and
/// shows: an SVG only where the server allows them, as the web app.
pub fn is_image(name: &str) -> bool {
    match extension(name).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => true,
        "svg" => SVGS.load(std::sync::atomic::Ordering::Relaxed),
        _ => false,
    }
}

/// The file kind as users say it: the extension in capitals, or "File".
pub fn kind(name: &str) -> String {
    let ext = extension(name);
    if ext.is_empty() {
        t!("attachments-file").to_string()
    } else {
        ext.to_ascii_uppercase()
    }
}

/// The icon for a file name.
pub fn icon_for(name: &str) -> LucideIcon {
    match extension(name).as_str() {
        ext if is_image(&format!("x.{ext}")) => LucideIcon::FileImage,
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "pages" => LucideIcon::FileText,
        "xls" | "xlsx" | "csv" | "numbers" => LucideIcon::FileSpreadsheet,
        "zip" | "tar" | "gz" | "7z" | "rar" | "dmg" => LucideIcon::FileArchive,
        "rs" | "js" | "ts" | "py" | "go" | "json" | "toml" | "yaml" | "yml" | "sh" | "html"
        | "css" => LucideIcon::FileCode,
        "mp4" | "mov" | "webm" | "mkv" => LucideIcon::FileVideoCamera,
        "mp3" | "wav" | "m4a" | "ogg" | "flac" => LucideIcon::FileMusic,
        _ => LucideIcon::File,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picture_drawn_past_its_preview_needs_the_file() {
        assert!(outgrows_preview(Some(4000.), 2400.));
        assert!(!outgrows_preview(Some(4000.), 1900.));
        // The preview is the whole picture.
        assert!(!outgrows_preview(Some(1200.), 9000.));
        assert!(!outgrows_preview(None, 9000.));
    }

    #[test]
    fn a_file_queued_offline_lets_the_post_go() {
        let mut tray = UploadTray::new("t");
        let added = tray.admit(vec![file("plan.pdf", 2_516_582)]);
        assert_eq!(tray.request_send(false), SendGate::Wait);
        assert!(tray.set_queued(&added[0].id));
        assert!(tray.has_queued());
        assert_eq!(tray.uploads()[0].meta().as_ref(), "Queued · 2.4 MB");
        assert_eq!(tray.gate(false), SendGate::Now);
        tray.set_status(&added[0].id, AttachmentStatus::Uploading(0.));
        assert!(!tray.has_queued());
        assert_eq!(tray.gate(false), SendGate::Wait);
    }

    #[test]
    fn a_renamed_file_keeps_its_place_and_uploads_again() {
        let mut tray = UploadTray::new("t");
        let added = tray.admit(vec![file("a.png", 10), file("b.png", 20)]);
        tray.set_status(&added[0].id, AttachmentStatus::Ready);
        let renamed = tray.rename(&added[0].id, "diagram.png".into()).unwrap();
        assert_ne!(renamed.id, added[0].id);
        assert_eq!(renamed.status, AttachmentStatus::Uploading(0.));
        let names: Vec<_> = tray.uploads().iter().map(|u| u.name.to_string()).collect();
        assert_eq!(names, ["diagram.png", "b.png"]);
        assert!(tray.rename("gone", "x".into()).is_none());
        assert!(tray.renamable(&renamed.id));
        assert!(!tray.renamable("kq3x9file"));
    }

    #[gpui_kit::test]
    fn only_a_file_dialog_that_did_not_open_says_so(cx: &mut gpui_kit::TestAppContext) {
        #[derive(Default)]
        struct Said(Option<SharedString>);
        impl gpui_kit::Global for Said {}
        let answer = |answer: Result<Option<u8>, &'static str>| {
            cx.update(|cx| {
                cx.set_global(Said::default());
                let say = |text, cx: &mut App| cx.set_global(Said(Some(text)));
                let answer = dialog_answer(async move { Ok::<_, ()>(answer) }, say, cx);
                cx.spawn(async move |_| answer.await).detach();
            });
            cx.run_until_parked();
            cx.update(|cx| cx.global::<Said>().0.clone())
        };
        assert_eq!(answer(Ok(Some(1))), None);
        assert_eq!(answer(Ok(None)), None);
        assert_eq!(answer(Err("no portal")), Some(t!("attachments-no-dialog")));
    }

    /// A large plain picture as Windows puts a screenshot on the clipboard.
    fn bitmap(color: image::Rgb<u8>) -> Arc<Image> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(640, 360, color)
            .write_to(&mut bytes, image::ImageFormat::Bmp)
            .unwrap();
        Arc::new(Image::from_bytes(ImageFormat::Bmp, bytes.into_inner()))
    }

    #[test]
    fn a_file_too_large_to_read_is_refused_by_its_size() {
        let mut tray = UploadTray::new("tray");
        tray.set_max_file_size(100 * 1024 * 1024);
        let film = PickedFile::unread("film.mkv", 3 * 1024 * 1024 * 1024);
        let accepted = tray.add([UploadSource::Picked(Arc::new(film))]);
        assert!(accepted.is_empty());
        let notice = tray.notice().expect("a word about it").to_string();
        assert!(notice.contains("film.mkv"), "{notice}");
        assert!(
            notice.contains("3 GB") || notice.contains("3.0 GB"),
            "{notice}"
        );
    }

    #[test]
    fn a_pasted_bitmap_goes_up_as_a_png() {
        let color = image::Rgb([9, 90, 200]);
        let pasted = bitmap(color);
        let mut tray = UploadTray::new("tray");
        // Smaller than the bitmap, not than what is sent.
        tray.set_max_file_size(100_000);
        let upload = tray.add([UploadSource::Image(pasted.clone())]).remove(0);
        assert!(upload.name.ends_with(".png"), "{}", upload.name);
        assert_eq!(upload.meta(), "PNG");

        let (sent, name) = upload.source.compressed(upload.name.to_string());
        assert_eq!(name, upload.name);
        let sent = sent.read().unwrap();
        assert!(sent.len() * 20 < pasted.bytes.len(), "{}", sent.len());
        let sent = image::load_from_memory_with_format(&sent, image::ImageFormat::Png).unwrap();
        let same = image::RgbImage::from_pixel(640, 360, color);
        assert_eq!(sent.into_rgb8(), same);

        // Another picture keeps its bytes and its name.
        let photo = UploadSource::Image(png(b"png"));
        let kept = photo.clone().compressed("a.png".into());
        assert_eq!(kept, (photo, "a.png".into()));
    }

    #[test]
    fn a_bitmap_without_opacity_is_not_see_through() {
        // 2 × 1 pixels of blue, green, red and an unused byte, described by
        // a header that calls that byte opacity.
        let pixels = [[1, 2, 3, 0], [4, 5, 6, 0]].concat();
        let mut bytes = b"BM".to_vec();
        for field in [130_u32, 0, 122, 108, 2, 1] {
            bytes.extend(field.to_le_bytes());
        }
        bytes.extend([1, 0, 32, 0]);
        for field in [3_u32, 8, 0, 0, 0, 0] {
            bytes.extend(field.to_le_bytes());
        }
        for mask in [0xFF_0000_u32, 0xFF00, 0xFF, 0xFF00_0000] {
            bytes.extend(mask.to_le_bytes());
        }
        bytes.resize(122, 0);
        bytes.extend(pixels);
        let sent = bitmap_to_png(&bytes).unwrap();
        let sent = image::load_from_memory(&sent).unwrap().into_rgba8();
        assert_eq!(sent.into_raw(), [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn a_bitmap_that_cannot_be_read_goes_as_it_is() {
        let broken = UploadSource::Image(Arc::new(Image::from_bytes(
            ImageFormat::Bmp,
            b"BM, but nothing else".to_vec(),
        )));
        let sent = broken.clone().compressed("shot.png".into());
        assert_eq!(sent, (broken, "shot.bmp".into()));
    }

    #[test]
    fn a_file_kept_offline_has_the_name_it_shows() {
        let home = tempfile::tempdir().unwrap();
        let outbox = home.path().join("outbox");
        let file = home.path().join("notes.txt");
        std::fs::write(&file, b"notes").unwrap();
        let picked = UploadSource::Path(file.clone());
        let keep = |id: &str, name: &str, source: &UploadSource| {
            keep_for_outbox(Some(&outbox), id, name, source).unwrap()
        };
        assert_eq!(keep("tray-1", "notes.txt", &picked), file);
        let renamed = keep("tray-2", "plan.txt", &picked);
        assert_eq!(renamed.file_name().unwrap(), "plan.txt");
        assert_eq!(std::fs::read(&renamed).unwrap(), b"notes");
        let pasted = keep("tray-3", "shot.png", &UploadSource::Image(png(b"png")));
        assert!(pasted.starts_with(&outbox));
        let bitmap = UploadSource::Image(bitmap(image::Rgb([9, 90, 200])));
        let kept = keep("tray-4", "shot.png", &bitmap);
        assert_eq!(kept.file_name().unwrap(), "shot.png");
        assert!(std::fs::read(&kept).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(std::fs::read(&pasted).unwrap(), b"png");

        for id in ["tray-1", "tray-2", "tray-3"] {
            drop_kept(Some(&outbox), id);
        }
        assert!(!renamed.exists() && !pasted.exists());
        assert!(file.exists(), "the user's own file stays");
    }

    #[test]
    fn a_file_moves_one_place_at_a_time() {
        let mut tray = UploadTray::new("t");
        let added = tray.admit(vec![file("a.png", 1), file("b.png", 2), file("c.png", 3)]);
        let names = |tray: &UploadTray| -> Vec<String> {
            tray.uploads().iter().map(|u| u.name.to_string()).collect()
        };
        assert_eq!(tray.move_upload(&added[2].id, true), Some((1, 3)));
        assert_eq!(names(&tray), ["a.png", "c.png", "b.png"]);
        assert_eq!(tray.move_upload(&added[0].id, true), None);
        assert_eq!(tray.move_upload(&added[1].id, false), None);
        assert_eq!(tray.move_upload(&added[0].id, false), Some((1, 3)));
        assert_eq!(names(&tray), ["c.png", "a.png", "b.png"]);
    }

    /// A post's files in a 900px column, keeping the cards clicked.
    #[derive(Default)]
    struct Cards {
        files: Vec<PostFile>,
        opened: Rc<std::cell::RefCell<Vec<SharedString>>>,
    }

    impl gpui_kit::Render for Cards {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let opened = self.opened.clone();
            div()
                .debug_selector(|| "files".into())
                .w(gpui_kit::px(900.))
                .child(post_files(
                    "cards",
                    &self.files,
                    |_, _, _| {},
                    move |file, _, _| opened.borrow_mut().push(file),
                    None,
                    None,
                    cx,
                ))
        }
    }

    /// The laid-out size of a post's files.
    fn files_size(
        files: Vec<PostFile>,
        cx: &mut gpui_kit::TestAppContext,
    ) -> gpui_kit::Size<gpui_kit::Pixels> {
        let (_, cx) = cx.add_window_view(move |_, _| Cards {
            files,
            ..Default::default()
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let files = cx.debug_bounds("files");
        files.expect("the files were laid out").size
    }

    #[gpui_kit::test]
    fn an_image_holds_its_size_until_its_thumbnail_arrives(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let file = |preview: Option<UploadSource>, width, height| PostFile {
            id: "f1".into(),
            name: "mockup.png".into(),
            size: 120_000,
            preview,
            width,
            height,
            missing: false,
        };
        // A real picture: bytes that will not decode show as missing.
        let picture = || {
            let mut bytes = Vec::new();
            image::DynamicImage::new_rgba8(4, 4)
                .write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageFormat::Png,
                )
                .unwrap();
            png(&bytes)
        };
        // The thumbnail is still on its way, then it lands.
        let waiting = files_size(vec![file(None, 1200, 800)], cx);
        let arrived = files_size(
            vec![file(Some(UploadSource::Image(picture())), 1200, 800)],
            cx,
        );
        assert_eq!(waiting, arrived, "the transcript does not jump");
        assert!(waiting.height > gpui_kit::px(100.), "{waiting:?}");
        // Without a size from the server, a fixed tile holds the place.
        let unsized_waiting = files_size(vec![file(None, 0, 0)], cx);
        let unsized_arrived =
            files_size(vec![file(Some(UploadSource::Image(picture())), 0, 0)], cx);
        assert_eq!(unsized_waiting, unsized_arrived);
        // A file that is not an image stays a card.
        let pdf = PostFile {
            name: "plan.pdf".into(),
            ..file(None, 0, 0)
        };
        assert!(matches!(pdf.shown_as(), Shown::Card));
        assert!(matches!(file(None, 0, 0).shown_as(), Shown::Loading));
    }

    /// A file card under a message names a file in full on hover when its
    /// name is cut off, as gpuicn's card does.
    #[gpui_kit::test]
    fn a_cut_off_file_name_shows_in_full_on_hover(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let file = PostFile {
            name: "Quarterly planning notes for the design review, final draft (2).pdf".into(),
            ..notes()
        };
        let (_, cx) = cx.add_window_view(|_, _| Cards {
            files: vec![file],
            ..Default::default()
        });
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        // The one card sits at the row's start: 240 × 56.
        let files = cx.debug_bounds("files").expect("the files are drawn");
        let card = files.origin + gpui_kit::point(gpui_kit::px(120.), gpui_kit::px(28.));
        cx.simulate_mouse_move(card, None, Default::default());
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("tooltip-label").is_some());
    }

    /// A composer's tray with its lightbox drawn over the whole window.
    struct TrayView {
        tray: UploadTray,
        lightbox: Entity<LightboxState>,
        _preview: Option<gpui_kit::Subscription>,
    }

    impl gpui_kit::Render for TrayView {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            div().size_full().child(self.lightbox.clone())
        }
    }

    /// A picture's size comes from its file after the lightbox has opened,
    /// maybe after it is drawn and zoomed. What is on screen then stays:
    /// the same zoom over the fitted size, and the same place. A large
    /// photo zoomed in is often still below 100% of its own size.
    #[gpui_kit::test]
    fn a_size_that_arrives_late_keeps_the_zoom_and_place(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{AppContext as _, point, px, size};
        cx.update(crate::test_support::init);
        let mut bytes = Vec::new();
        image::DynamicImage::new_luma8(2000, 1500)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let photo = png(&bytes);
        let mut tray = UploadTray::new("t");
        tray.add([UploadSource::Image(photo.clone())]);
        let (view, cx) = cx.add_window_view(|_, cx| TrayView {
            tray,
            lightbox: cx.new(|_| LightboxState::new([])),
            _preview: None,
        });
        let lightbox = view.read_with(cx, |view, _| view.lightbox.clone());
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        };
        cx.simulate_resize(size(px(1200.), px(800.)));

        // The photo is decoded already, so the lightbox draws it while its
        // size is still being read.
        lightbox.update(cx, |state, cx| {
            let source = decoded_images::source(&photo, Fit::Full);
            state.set_images([LightboxImage::new(source, "photo.png")], 0, cx);
        });
        draw(cx);
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            let lightbox = view.lightbox.clone();
            view._preview = Some(view.tray.preview(0, &lightbox, |view| &view.tray, cx));
        });
        draw(cx);
        let width =
            |state: &LightboxState| f32::from(state.drawn_size(0).expect("the photo").width);
        let (zoomed, pan) = lightbox.update(cx, |state, cx| {
            let fitted = width(state);
            state.zoom_in(cx);
            state.zoom_in(cx);
            state.zoom_in(cx);
            state.pan_by(point(px(40.), px(-30.)), cx);
            (width(state) / fitted, state.pan())
        });
        assert!(zoomed > 1.2, "{zoomed}");
        assert_ne!(pan, point(px(0.), px(0.)));

        // Now the size lands.
        cx.run_until_parked();
        draw(cx);
        lightbox.update(cx, |state, cx| {
            assert_eq!(
                state.current().and_then(|image| image.size),
                Some(size(px(2000.), px(1500.)))
            );
            let (after, place) = (width(state), state.pan());
            state.reset_zoom(cx);
            let after = after / width(state);
            assert!((after - zoomed).abs() < 0.01, "{zoomed} became {after}");
            assert_eq!(place, pan);
        });
    }

    #[test]
    fn only_a_mostly_sideways_scroll_stays_in_the_strip() {
        use gpui_kit::{point, px};
        assert!(horizontal_swipe(point(px(-12.), px(3.))));
        assert!(!horizontal_swipe(point(px(2.), px(-9.))));
        assert!(!horizontal_swipe(point(px(0.), px(0.))));
    }

    #[test]
    fn kinds_and_icons_follow_the_extension() {
        assert_eq!(kind("deck.PDF"), "PDF");
        assert_eq!(kind("Makefile"), "File");
        assert!(is_image("shot.png"));
        assert!(!is_image("notes.md"));
        allow_svgs(false);
        assert!(!is_image("logo.svg"));
        allow_svgs(true);
        assert!(is_image("logo.svg"));
        assert_eq!(icon_for("report.xlsx"), LucideIcon::FileSpreadsheet);
        assert_eq!(icon_for("main.rs"), LucideIcon::FileCode);
        assert_eq!(icon_for("thing"), LucideIcon::File);
    }

    #[test]
    fn posted_files_keep_image_bytes_only_for_images() {
        let image = PostFile::from_upload(Upload::from_image("u1", png(b"png")));
        assert!(image.image().is_some());
        let doc = PostFile::from_upload(Upload::from_path("u2", "notes.pdf".into()));
        assert!(doc.preview.is_none());
        assert_eq!(doc.meta().as_ref(), "PDF · 0 B");
    }

    fn notes() -> PostFile {
        PostFile {
            id: "f1".into(),
            name: "notes.pdf".into(),
            size: 2_516_582,
            ..Default::default()
        }
    }

    #[test]
    fn a_card_says_where_its_download_is() {
        let notes = notes();
        let arriving = FileDownload::Downloading {
            received: 1_056_965,
            total: Some(2_516_582),
        };
        assert_eq!(arriving.meta(&notes).as_ref(), "Downloading… 42%");
        let no_size = FileDownload::Downloading {
            received: 3 * 1024 * 1024,
            total: None,
        };
        assert_eq!(no_size.meta(&notes).as_ref(), "Downloading… 3.0 MB");
        let saved = FileDownload::Saved("/tmp/notes.pdf".into());
        assert_eq!(saved.meta(&notes).as_ref(), "Downloaded · PDF · 2.4 MB");
        assert_eq!(
            FileDownload::Failed.meta(&notes).as_ref(),
            "Download failed · Click to retry"
        );
        assert_eq!(arriving.icon(&notes.name), LucideIcon::FileText);
        assert_eq!(saved.icon(&notes.name), LucideIcon::CircleCheck);
        assert_eq!(
            FileDownload::Failed.icon(&notes.name),
            LucideIcon::CircleExclamationPoint
        );
    }

    #[gpui_kit::test]
    fn a_file_card_asks_for_its_file_in_every_download_state(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, point, px};
        cx.update(crate::init_for_tests);
        let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Cards {
            files: vec![notes()],
            opened: opened.clone(),
        });
        let states = [
            None,
            Some(FileDownload::Downloading {
                received: 10,
                total: Some(100),
            }),
            Some(FileDownload::Failed),
            Some(FileDownload::Saved("/tmp/notes.pdf".into())),
        ];
        for (clicks, state) in states.into_iter().enumerate() {
            cx.update(|window, cx| {
                if let Some(state) = state {
                    Downloads::set(cx, "f1".into(), state);
                }
                window.refresh();
            });
            cx.run_until_parked();
            // The card is the first thing in the window.
            cx.simulate_click(point(px(40.), px(20.)), Modifiers::none());
            assert_eq!(opened.borrow().len(), clicks + 1);
        }
        assert!(opened.borrow().iter().all(|id| id.as_ref() == "f1"));
    }

    /// A PDF card and a zip card, in a view that previews files: what each
    /// click asked for.
    struct PreviewingProbe {
        asked: Rc<std::cell::RefCell<Vec<String>>>,
    }

    impl gpui_kit::Render for PreviewingProbe {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let (opened, saved) = (self.asked.clone(), self.asked.clone());
            let zip = PostFile {
                id: "f2".into(),
                name: "assets.zip".into(),
                ..notes()
            };
            div().size(gpui_kit::px(600.)).child(post_files(
                "probe",
                &[notes(), zip],
                |_, _, _| {},
                move |file, _, _| opened.borrow_mut().push(format!("open {file}")),
                None,
                Some(Rc::new(
                    move |file: SharedString, _: &mut Window, _: &mut App| {
                        saved.borrow_mut().push(format!("download {file}"))
                    },
                )),
                cx,
            ))
        }
    }

    /// #2087: a PDF card, which opens in the viewer, has a Download button
    /// of its own: a click on it downloads without opening, a click on the
    /// rest of the card opens it. A card that just downloads has none.
    #[gpui_kit::test]
    fn a_pdf_card_downloads_from_its_button_and_opens_from_the_rest(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::{Modifiers, point, px, test::TestQueryExt as _};
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let window = cx.add_window({
            let asked = asked.clone();
            move |_, _| PreviewingProbe { asked }
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let buttons = cx.update(|window, _| window.find_all_by_label("Download").len());
        assert_eq!(buttons, 1, "only the PDF card has a Download button");
        let button = cx.update(|window, _| window.find_by_label("Download").bounds());
        cx.simulate_click(button.center(), Modifiers::none());
        assert_eq!(*asked.borrow(), ["download f1"], "the viewer doesn't open");
        cx.simulate_click(point(px(40.), px(20.)), Modifiers::none());
        assert_eq!(*asked.borrow(), ["download f1", "open f1"]);
    }

    /// Two PDF cards in a column this wide.
    struct TwoCards(f32);

    impl gpui_kit::Render for TwoCards {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let plan = PostFile {
                id: "f2".into(),
                ..notes()
            };
            let column = div().w(gpui_kit::px(self.0)).child(post_files(
                "two",
                &[notes(), plan],
                |_, _, _| {},
                |_, _, _| {},
                None,
                Some(Rc::new(|_, _: &mut Window, _: &mut App| {})),
                cx,
            ));
            div().flex().items_start().child(column)
        }
    }

    #[gpui_kit::test]
    fn file_cards_stay_inside_a_narrow_column(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, test::TestQueryExt as _};
        cx.update(crate::init_for_tests);
        for (width, stacked) in [(600., false), (400., true)] {
            let (_, cx) = cx.add_window_view(|_, _| TwoCards(width));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            // Download is the end of each card.
            let ends = cx.update(|window, _| window.find_all_by_label("Download"));
            let ends: Vec<_> = ends.iter().map(|end| end.bounds()).collect();
            assert_eq!(ends.len(), 2);
            assert!(
                ends.iter().all(|end| end.right() <= px(width)),
                "{width}: {ends:?}"
            );
            assert_eq!(
                ends[1].top() >= ends[0].bottom(),
                stacked,
                "{width}: {ends:?}"
            );
        }
    }

    fn file(name: &str, size: u64) -> Upload {
        Upload {
            id: "".into(),
            name: name.to_owned().into(),
            size,
            source: UploadSource::Path(name.into()),
            status: AttachmentStatus::Uploading(0.),
            queued: false,
        }
    }

    fn tray_with(count: usize) -> UploadTray {
        let mut tray = UploadTray::new("upload");
        let files = (0..count).map(|i| file(&format!("f{i}.txt"), 10)).collect();
        assert_eq!(tray.admit(files).len(), count);
        tray
    }

    /// Every upload goes through one sync engine, which knows it by its id:
    /// two composers, or two windows, must not both have an "upload-1".
    #[test]
    fn files_in_two_composers_never_share_an_id() {
        let mut trays = [UploadTray::new("upload"), UploadTray::new("upload")];
        let ids = trays.each_mut().map(|tray| {
            let added = tray.admit(vec![file("a.txt", 5)]).remove(0).id;
            let renamed = tray.rename(&added, "b.txt".into()).unwrap().id;
            assert!(tray.renamable(&renamed));
            [added, renamed]
        });
        let mut all = ids.concat();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4, "{ids:?}");
    }

    #[test]
    fn an_empty_file_goes_with_a_word_about_it() {
        let mut tray = UploadTray::new("upload");
        let accepted = tray.admit(vec![file("blank.txt", 0), file("a.txt", 5)]);
        assert_eq!(accepted.len(), 2);
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some("blank.txt is empty. It was added anyway.")
        );
        tray.admit(vec![file("b.txt", 0), file("c.txt", 0)]);
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some("2 of the files are empty. They were added anyway.")
        );
    }

    #[test]
    fn a_file_over_the_limit_stays_out_and_says_why() {
        let mut tray = UploadTray::new("upload");
        tray.set_max_file_size(52_428_800);
        let accepted = tray.admit(vec![file("demo.mov", 120 * 1024 * 1024), file("a.txt", 5)]);
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].name.as_ref(), "a.txt");
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some("demo.mov is 120 MB. Files must be under 50 MB.")
        );
        // Exactly the limit is fine.
        assert_eq!(tray.admit(vec![file("b.bin", 52_428_800)]).len(), 1);
        assert_eq!(tray.notice(), None, "a clean add clears the line");
        tray.admit(vec![file("c.iso", u64::MAX), file("d.iso", u64::MAX)]);
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some("2 files were not added. Files must be under 50 MB.")
        );
    }

    #[test]
    fn the_eleventh_file_stays_out() {
        let mut tray = tray_with(9);
        let accepted = tray.admit(vec![file("ten.txt", 1), file("eleven.txt", 1)]);
        assert_eq!(accepted.len(), 1);
        assert_eq!(tray.uploads().len(), MAX_FILE_COUNT);
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some("eleven.txt was not added: a message can carry 10 files.")
        );
        tray.admit(vec![
            file("x", 1),
            file("huge", 200 * 1024 * 1024),
            file("y", 1),
        ]);
        assert_eq!(
            tray.notice().map(|n| n.as_ref()),
            Some(
                "huge is 200 MB. Files must be under 100 MB. \
                 2 files were not added: a message can carry 10 files."
            )
        );
        // Removing one makes room again and clears the line.
        let first = tray.uploads()[0].id.clone();
        tray.remove(&first);
        assert_eq!(tray.notice(), None);
        assert_eq!(tray.admit(vec![file("again.txt", 1)]).len(), 1);
    }

    #[test]
    fn send_waits_for_uploads_then_goes() {
        let mut tray = tray_with(2);
        let ids: Vec<SharedString> = tray.uploads().iter().map(|u| u.id.clone()).collect();
        assert_eq!(tray.request_send(true), SendGate::Wait);
        assert!(tray.is_queued());
        assert!(!tray.set_status(&ids[0], AttachmentStatus::Uploading(0.5)));
        assert!(!tray.set_status(&ids[0], AttachmentStatus::Ready));
        assert!(tray.is_queued(), "still waiting on the second file");
        assert!(tray.set_status(&ids[1], AttachmentStatus::Ready), "now due");
        assert!(!tray.is_queued());
        assert_eq!(tray.request_send(true), SendGate::Now);
        assert_eq!(tray.take().len(), 2);
        assert!(tray.is_empty());
    }

    #[test]
    fn a_failed_upload_drops_the_waiting_send() {
        let mut tray = tray_with(2);
        let ids: Vec<SharedString> = tray.uploads().iter().map(|u| u.id.clone()).collect();
        assert_eq!(tray.request_send(false), SendGate::Wait);
        assert!(!tray.set_status(&ids[0], AttachmentStatus::Failed));
        assert!(!tray.is_queued());
        assert!(tray.notice().is_some_and(|n| n.starts_with("Not sent")));
        assert!(
            !tray.set_status(&ids[1], AttachmentStatus::Ready),
            "nothing goes by itself"
        );
        assert_eq!(tray.gate(true), SendGate::Blocked);
        // Removing the failed file leaves a ready tray.
        assert!(!tray.remove(&ids[0]), "no send was waiting");
        assert_eq!(tray.gate(false), SendGate::Now);
    }

    #[test]
    fn removing_the_last_uploading_file_sends_the_waiting_message() {
        let mut tray = tray_with(2);
        let ids: Vec<SharedString> = tray.uploads().iter().map(|u| u.id.clone()).collect();
        tray.set_status(&ids[0], AttachmentStatus::Ready);
        assert_eq!(tray.request_send(true), SendGate::Wait);
        assert!(tray.remove(&ids[1]));
    }

    #[test]
    fn an_empty_tray_gates_on_the_text() {
        let mut tray = UploadTray::new("upload");
        assert_eq!(tray.gate(false), SendGate::Blocked);
        assert_eq!(tray.gate(true), SendGate::Now);
        assert_eq!(tray.request_send(false), SendGate::Blocked);
        assert!(!tray.is_queued());
        assert_eq!(drop_title("general", false), "Drop to upload to #general");
        assert_eq!(
            drop_title("Priya Nair", true),
            "Drop to upload to Priya Nair"
        );
    }

    struct DropProbe {
        dropped: Rc<std::cell::RefCell<Vec<PathBuf>>>,
    }

    impl gpui_kit::Render for DropProbe {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let dropped = self.dropped.clone();
            div()
                .relative()
                .size(gpui_kit::px(400.))
                .on_drop(move |paths: &ExternalPaths, _, _| {
                    dropped.borrow_mut().extend(paths.paths().iter().cloned())
                })
                .children(drop_overlay(
                    "probe.drop",
                    "Drop to upload to #general",
                    "Files go into the message you are writing.",
                    false,
                    cx,
                ))
        }
    }

    #[gpui_kit::test]
    fn the_overlay_shows_while_files_are_dragged_and_takes_the_drop(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::{FileDropEvent, InputEvent as _, point, px};
        cx.update(crate::init_for_tests);
        let dropped = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view({
            let dropped = dropped.clone();
            move |_, _| DropProbe { dropped }
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx))
        };
        let paths = || ExternalPaths(vec![PathBuf::from("/tmp/notes.pdf")].into());
        let at = point(px(200.), px(200.));
        draw(cx);
        assert!(
            cx.debug_bounds("drop-overlay").is_none(),
            "nothing until a drag"
        );

        cx.update(|window, cx| {
            window.dispatch_event(
                FileDropEvent::Entered {
                    position: at,
                    paths: paths(),
                }
                .to_platform_input(),
                cx,
            )
        });
        draw(cx);
        let overlay = cx
            .debug_bounds("drop-overlay")
            .expect("shown on drag-enter");
        assert_eq!(overlay.size.width, px(400.), "covers the whole region");

        cx.update(|window, cx| {
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx)
        });
        draw(cx);
        assert!(cx.debug_bounds("drop-overlay").is_none(), "gone on leave");

        // Text from another app is not for uploading: nothing here takes it.
        let accepted = cx.update(|window, cx| {
            window
                .dispatch_event(
                    FileDropEvent::TextEntered {
                        position: at,
                        text: DraggedText::new("words"),
                    }
                    .to_platform_input(),
                    cx,
                )
                .accepts_drop
        });
        assert!(!accepted);
        draw(cx);
        assert!(
            cx.debug_bounds("drop-overlay").is_none(),
            "text shows no overlay"
        );
        cx.update(|window, cx| {
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx)
        });

        cx.update(|window, cx| {
            window.dispatch_event(
                FileDropEvent::Entered {
                    position: at,
                    paths: paths(),
                }
                .to_platform_input(),
                cx,
            );
        });
        draw(cx);
        cx.update(|window, cx| {
            window.dispatch_event(
                FileDropEvent::Submit { position: at }.to_platform_input(),
                cx,
            )
        });
        draw(cx);
        assert_eq!(
            dropped.borrow().as_slice(),
            [PathBuf::from("/tmp/notes.pdf")]
        );
        assert!(
            cx.debug_bounds("drop-overlay").is_none(),
            "gone after the drop"
        );
    }

    #[test]
    fn a_pasted_image_is_named_for_when_it_was_pasted() {
        let now: jiff::Zoned = "2026-12-02T09:05:41[UTC]".parse().unwrap();
        assert_eq!(
            pasted_image_name(ImageFormat::Png, &now).as_ref(),
            "Image Pasted at 2026-12-2 09-05.png"
        );
        assert_eq!(
            pasted_image_name(ImageFormat::Jpeg, &now).as_ref(),
            "Image Pasted at 2026-12-2 09-05.jpeg"
        );
        assert_eq!(
            pasted_image_name(ImageFormat::Svg, &now).as_ref(),
            "Image Pasted at 2026-12-2 09-05.svg"
        );
    }

    #[test]
    fn pasted_images_are_named_and_thumbnailed() {
        let upload = Upload::from_image("u1", png(b"not really png"));
        assert!(upload.name.starts_with("Image Pasted at "));
        assert!(upload.name.ends_with(".png"));
        assert!(upload.image().is_some());
        assert_eq!(upload.meta().as_ref(), "PNG · 14 B");
        assert!(!upload.is_ready());
        assert!(upload.ready(14).is_ready());
    }
}
