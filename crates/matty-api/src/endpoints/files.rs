//! Files: upload with progress, and the bytes of files, thumbnails,
//! previews, emoji and proxied images (PLAN §2, §6.3, §6.6).
//!
//! Every download returns the bytes with their content type, and, like every
//! request, never follows a redirect to another host.

use std::{path::PathBuf, sync::Arc};
#[cfg(not(target_family = "wasm"))]
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[cfg(not(target_family = "wasm"))]
use bytes::Bytes;
#[cfg(not(target_family = "wasm"))]
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use reqwest::{
    Method,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize};

use url::Url;

use crate::{ApiError, Client, Fetched, Result, client::decode, models::FileInfo};

/// How long an upload may stand still while there is more to send, and how long
/// the server may take over the whole file. On a network that hangs it would
/// otherwise wait for [`crate::client::UPLOAD_TIMEOUT`]. The system takes up to
/// a few megabytes before they are sent, so slow networks need a while.
#[cfg(not(target_family = "wasm"))]
const STILL: Still = Still {
    sending: Duration::from_secs(90),
    answering: Duration::from_secs(5 * 60),
};
/// How long a download may stand still.
#[cfg(not(target_family = "wasm"))]
const NEXT_PIECE: Duration = Duration::from_secs(30);

#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy)]
struct Still {
    sending: Duration,
    answering: Duration,
}

/// Runs `upload`, unless what it has `sent` of `total` stays the same for too
/// long.
#[cfg(not(target_family = "wasm"))]
async fn moving<T>(
    upload: impl Future<Output = Result<T>>,
    sent: &AtomicU64,
    total: u64,
    still: Still,
) -> Result<T> {
    let mut upload = std::pin::pin!(upload);
    loop {
        let before = sent.load(Ordering::Relaxed);
        let wait = if before < total {
            still.sending
        } else {
            still.answering
        };
        match crate::rt::timeout(wait, &mut upload).await {
            Ok(done) => return done,
            Err(_) if sent.load(Ordering::Relaxed) == before => return Err(ApiError::Timeout),
            Err(_) => {}
        }
    }
}

/// Bytes handed to the connection between progress reports.
#[cfg(not(target_family = "wasm"))]
const CHUNK: usize = 64 * 1024;

/// A file to upload into a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    /// The channel the file will be posted in.
    pub channel_id: String,
    /// Matty's id for this upload.
    pub client_id: String,
    /// The file name the server stores and shows.
    pub file_name: String,
    /// The file's contents.
    pub contents: Contents,
}

/// What an [`Upload`] sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    /// Bytes that are in memory anyway, such as a pasted picture.
    Bytes(Vec<u8>),
    /// A file on disk, read a piece at a time as the server takes it.
    Path(PathBuf),
}

#[cfg(not(target_family = "wasm"))]
impl Contents {
    /// The length, and the pieces that add up to it.
    async fn open(self) -> Result<(u64, stream::BoxStream<'static, std::io::Result<Bytes>>)> {
        use tokio::io::AsyncReadExt as _;
        match self {
            Self::Bytes(bytes) => Ok(in_memory(bytes)),
            Self::Path(path) => {
                let unreadable = |error: std::io::Error| ApiError::Unreadable(error.to_string());
                let mut file = tokio::fs::File::open(path).await.map_err(unreadable)?;
                let about = file.metadata().await.map_err(unreadable)?;
                if !about.is_file() {
                    return Err(ApiError::Unreadable("not a file".into()));
                }
                let length = about.len();
                if length == 0 {
                    // Some network folders say 0 for a file whose length they
                    // don't know, so only reading it tells.
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes).await.map_err(unreadable)?;
                    return Ok(in_memory(bytes));
                }
                Ok((length, pieces(file, length).boxed()))
            }
        }
    }
}

/// What [`Contents::open`] gives for `bytes`.
#[cfg(not(target_family = "wasm"))]
fn in_memory(bytes: Vec<u8>) -> (u64, stream::BoxStream<'static, std::io::Result<Bytes>>) {
    let bytes = Bytes::from(bytes);
    let length = bytes.len();
    let pieces = (0..length)
        .step_by(CHUNK)
        .map(move |start| Ok(bytes.slice(start..(start + CHUNK).min(length))));
    (length as u64, stream::iter(pieces).boxed())
}

/// The first `length` bytes of `file`: the server is told the length before
/// the first piece, so a file that grows meanwhile is cut there, and one
/// that shrinks fails the upload.
#[cfg(not(target_family = "wasm"))]
fn pieces(
    file: tokio::fs::File,
    length: u64,
) -> impl stream::Stream<Item = std::io::Result<Bytes>> {
    use tokio::io::AsyncReadExt as _;
    stream::try_unfold(file.take(length), |mut file| async move {
        if file.limit() == 0 {
            return Ok(None);
        }
        let mut piece = bytes::BytesMut::with_capacity(CHUNK);
        if file.read_buf(&mut piece).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Some((piece.freeze(), file)))
    })
}

/// The answer to `POST files`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Uploaded {
    /// The stored files; their ids go in the post's `file_ids`.
    #[serde(deserialize_with = "crate::models::null_as_default")]
    pub file_infos: Vec<FileInfo>,
}

/// Reports upload progress: bytes of the file sent so far, and the total.
/// Called from the connection's task, so keep it quick.
pub type Progress = Arc<dyn Fn(u64, u64) + Send + Sync>;

#[derive(Deserialize)]
struct PublicLink {
    link: String,
}

endpoints! {
    /// `POST files`: uploads one file, streaming it and calling `progress` as
    /// it goes, with sent bytes rising to the total. Dropping the future
    /// cancels the upload and closes its connection.
    upload_file(upload: Upload, progress: Progress) -> Uploaded
        = upload_to("files", upload, progress);

    /// `GET files/{file_id}`: the file itself, in memory, up to
    /// [`crate::client::MAX_FETCHED_FILE`] bytes whatever size the server
    /// sends or says.
    file(file_id: &str, etag: Option<&str>) -> Fetched
        = get_bytes_capped("files/{file_id}", &[], etag, crate::client::MAX_FETCHED_FILE);

    /// `GET files/{file_id}` in memory whatever its size, for the browser,
    /// which saves files from memory: nothing the user asks to save is
    /// refused for being large.
    whole_file(file_id: &str) -> Fetched = get_bytes_long("files/{file_id}");

    /// `GET files/{file_id}/thumbnail`: a small JPEG of an image.
    file_thumbnail(file_id: &str, etag: Option<&str>) -> Fetched
        = get_bytes("files/{file_id}/thumbnail", etag);

    /// `GET files/{file_id}/preview`: an image scaled for the timeline.
    file_preview(file_id: &str, etag: Option<&str>) -> Fetched
        = get_bytes("files/{file_id}/preview", etag);

    /// `GET emoji/{emoji_id}/image`: a custom emoji's image.
    emoji_image(emoji_id: &str, etag: Option<&str>) -> Fetched
        = get_bytes("emoji/{emoji_id}/image", etag);

    /// `GET teams/{team_id}/image`: a team's icon.
    team_icon(team_id: &str, etag: Option<&str>) -> Fetched
        = get_bytes("teams/{team_id}/image", etag);

    /// `GET image?url=`: an outside image through the server's proxy. When
    /// the server's proxy is off it redirects to the image, which is
    /// [`ApiError::Redirected`] with the image's own URL.
    proxied_image(url: &str) -> Fetched
        = get_bytes_query("image", &[("url", url.to_owned())], None);
}

impl Client {
    /// `POST files?bookmark=true`: uploads a file for a channel's file
    /// bookmark (#226). The server keeps it for the bookmark rather than
    /// a post; its id goes in the bookmark's `file_id`.
    pub async fn upload_bookmark_file(
        &self,
        upload: Upload,
        progress: Progress,
    ) -> Result<FileInfo> {
        let uploaded = self
            .upload_to("files?bookmark=true", upload, progress)
            .await?;
        uploaded
            .file_infos
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::Decode("the server stored no file".into()))
    }

    async fn upload_to(&self, path: &str, upload: Upload, progress: Progress) -> Result<Uploaded> {
        #[cfg(not(target_family = "wasm"))]
        let (file, sent, total) = {
            let (total, pieces) = upload.contents.open().await?;
            let sent = Arc::new(AtomicU64::new(0));
            progress(0, total);
            let counted = sent.clone();
            let pieces = pieces.inspect_ok(move |piece| {
                let piece = piece.len() as u64;
                progress(counted.fetch_add(piece, Ordering::Relaxed) + piece, total);
            });
            let body = reqwest::Body::wrap_stream(pieces);
            (Part::stream_with_length(body, total), sent, total)
        };
        // fetch() takes the whole body at once; progress jumps to done.
        #[cfg(target_family = "wasm")]
        let file = {
            let bytes = match upload.contents {
                Contents::Bytes(bytes) => bytes,
                Contents::Path(path) => {
                    std::fs::read(path).map_err(|error| ApiError::Unreadable(error.to_string()))?
                }
            };
            let total = bytes.len() as u64;
            progress(0, total);
            progress(total, total);
            Part::bytes(bytes)
        };
        let file = file.file_name(upload.file_name);
        // The server reads fields in order: the channel must come first.
        let form = Form::new()
            .text("channel_id", upload.channel_id)
            .text("client_ids", upload.client_id)
            .part("files", file);
        let send = async { decode(self.send_multipart(path, form).await?).await };
        #[cfg(not(target_family = "wasm"))]
        let send = moving(send, &sent, total, STILL);
        send.await
    }

    /// `GET files/{file_id}` as it arrives, for saving a file (#151): hands
    /// each piece of the body to `chunk` with the bytes received so far and
    /// the length the server gave, if any. An error from `chunk` stops the
    /// download. Allows a long transfer rather than the usual timeout, and
    /// returns the bytes received. Not in the browser, which saves files
    /// itself.
    #[cfg(not(target_family = "wasm"))]
    pub async fn download_file(
        &self,
        file_id: &str,
        mut chunk: impl FnMut(&[u8], u64, Option<u64>) -> std::io::Result<()>,
    ) -> Result<u64> {
        let path = format!("files/{file_id}");
        let still = |_| ApiError::Timeout;
        let start = crate::rt::timeout(NEXT_PIECE, self.send_long_get(&path));
        let mut response = start.await.map_err(still)??;
        let total = response.content_length();
        let mut received = 0u64;
        while let Some(piece) = crate::rt::timeout(NEXT_PIECE, response.chunk())
            .await
            .map_err(still)?
            .map_err(ApiError::from_transport)?
        {
            received += piece.len() as u64;
            chunk(&piece, received, total).map_err(|error| ApiError::Io(error.to_string()))?;
        }
        Ok(received)
    }

    /// `GET files/{file_id}/info`: a file's name, size and shape. The user has
    /// to have uploaded it, or be able to read the message it is in.
    pub async fn file_info(&self, file_id: &str) -> Result<FileInfo> {
        self.get(&format!("files/{file_id}/info")).await
    }

    /// `GET files/{file_id}/link`: a public link, when the server allows them.
    pub async fn file_link(&self, file_id: &str) -> Result<String> {
        self.get::<PublicLink>(&format!("files/{file_id}/link"))
            .await
            .map(|public| public.link)
    }

    /// An image a message shows from outside the server (#159), from where
    /// the webapp's `getImageSrc` takes it: [`Client::proxied_image`] when
    /// `proxy` is on and the image is not on this server, its own URL with
    /// [`Client::outside_image`] otherwise. One the server's API holds, such
    /// as a file, is asked for with the session, as a browser would. Only
    /// `http` and `https` images are taken.
    pub async fn remote_image(&self, url: &str, proxy: bool) -> Result<Fetched> {
        self.image_at(url, proxy, false).await
    }

    /// The same for an image that shows without being asked for, such as a
    /// webhook's icon: without the proxy, only [`Client::public_image`].
    pub async fn remote_public_image(&self, url: &str, proxy: bool) -> Result<Fetched> {
        self.image_at(url, proxy, true).await
    }

    async fn image_at(&self, url: &str, proxy: bool, public_only: bool) -> Result<Fetched> {
        let (parsed, proxied) = self.remote_image_route(url, proxy)?;
        if let Some(path) = self.held_image(&parsed)? {
            let response = self.send_with(Method::GET, path, &[], None, &[]).await?;
            return crate::client::image_body(response).await;
        }
        if proxied {
            self.proxied_image(url).await
        } else if public_only {
            self.public_image(url).await
        } else {
            self.outside_image(url).await
        }
    }

    /// The API path of `url` when it is one of this server's own that holds
    /// images. Only these: any other text joined to the API's address could
    /// make an address elsewhere.
    fn held_image<'a>(&self, url: &'a Url) -> Result<Option<&'a str>> {
        let api = self.api_url("")?;
        Ok(url.as_str().strip_prefix(api.as_str()).filter(|path| {
            let path = path.split('?').next().unwrap_or(path);
            let parts: Vec<&str> = path.split('/').collect();
            matches!(
                parts[..],
                ["files", _]
                    | ["files", _, "thumbnail" | "preview"]
                    | ["users" | "teams" | "emoji", _, "image"]
            )
        }))
    }

    /// `url` parsed, and whether it goes through the proxy.
    fn remote_image_route(&self, url: &str, proxy: bool) -> Result<(Url, bool)> {
        let parsed = Url::parse(url).map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(ApiError::InvalidUrl(format!("not a web link: {url}")));
        }
        let on_server = self.is_on_server(&parsed);
        Ok((parsed, proxy && !on_server))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use super::{STILL, moving};
    use crate::{ApiError, Client};

    #[tokio::test(start_paused = true)]
    async fn an_upload_that_stands_still_ends_and_a_slow_one_does_not() {
        let start = tokio::time::Instant::now();
        let sent = AtomicU64::new(3);
        let hung = std::future::pending::<crate::Result<()>>();
        let ended = moving(hung, &sent, 10, STILL).await;
        assert_eq!(ended, Err(ApiError::Timeout));
        assert_eq!(start.elapsed(), STILL.sending);

        let sent = AtomicU64::new(0);
        let slow = async {
            for _ in 0..10 {
                tokio::time::sleep(STILL.sending - Duration::from_secs(1)).await;
                sent.fetch_add(1, Ordering::Relaxed);
            }
            // The server looks at the whole file.
            tokio::time::sleep(STILL.answering - Duration::from_secs(1)).await;
            Ok(())
        };
        assert_eq!(moving(slow, &sent, 10, STILL).await, Ok(()));
    }

    fn client() -> Client {
        Client::new("https://chat.example.com/team-chat").unwrap()
    }

    fn proxied(url: &str, proxy: bool) -> bool {
        client().remote_image_route(url, proxy).unwrap().1
    }

    #[test]
    fn an_outside_image_goes_through_the_server_when_its_proxy_is_on() {
        for url in [
            "https://cdn.example.org/a b.png?size=2&x=y",
            // The same host under another path is not this server.
            "https://chat.example.com/other/logo.png",
        ] {
            assert!(proxied(url, true), "{url}");
            assert!(!proxied(url, false), "{url}");
        }
        let on_server = "https://chat.example.com/team-chat/static/logo.png";
        assert!(!proxied(on_server, true));
        assert!(!proxied(on_server, false));
    }

    #[test]
    fn only_web_images_are_taken() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:image/png;base64,AA",
            "nope",
        ] {
            for proxy in [true, false] {
                let refused = client().remote_image_route(url, proxy);
                assert!(
                    matches!(refused, Err(ApiError::InvalidUrl(_))),
                    "{url} {proxy}"
                );
            }
        }
    }
}
