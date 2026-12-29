//! Browser-only pieces of sync.

use wasm_bindgen::JsCast;

/// Hands `bytes` to the browser as a download named `name`; the browser
/// asks where to save it or puts it in its downloads folder.
pub(crate) fn save_download(name: &str, bytes: &[u8]) -> Result<(), String> {
    let fail = |what: &str| {
        tracing::warn!(what, "the browser could not save a download");
        "The browser couldn't save it.".to_owned()
    };
    let window = web_sys::window().ok_or_else(|| fail("no window"))?;
    let document = window.document().ok_or_else(|| fail("no document"))?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).map_err(|_| fail("blob"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| fail("url"))?;
    let link = document
        .create_element("a")
        .ok()
        .and_then(|element| element.dyn_into::<web_sys::HtmlAnchorElement>().ok())
        .ok_or_else(|| fail("link"))?;
    link.set_href(&url);
    link.set_download(name);
    link.click();
    // Revoking at once can cancel the download before it starts.
    matty_api::rt::spawn(async move {
        matty_api::rt::sleep(std::time::Duration::from_secs(60)).await;
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    Ok(())
}

/// Tells the engine when the browser says the network changed or the page
/// is shown again (a tab picked, a lid opened, a page back from the
/// back/forward cache), as `netwatch` and `wake` do on a computer. The
/// engine then finds out within seconds whether its connection still
/// works, and keeps it if it does. Without this a page whose connection
/// died while the laptop slept, or moved between networks, went on waiting
/// for it: new messages came half a minute to a minute late.
pub(crate) fn watch_network(
    engine: tokio::sync::mpsc::WeakUnboundedSender<crate::engine::Message>,
) {
    use crate::Command;
    use crate::engine::Message;
    let Some(window) = web_sys::window() else {
        return;
    };
    let document = window.document();
    let shown = document.clone();
    let check = move || {
        // `visibilitychange` also says when the page is hidden.
        if shown.as_ref().is_some_and(web_sys::Document::hidden) {
            return;
        }
        if let Some(engine) = engine.upgrade()
            && engine
                .send(Message::Command(Command::CheckConnection))
                .is_err()
        {
            tracing::debug!("the sync engine has stopped");
        }
    };
    let listener = wasm_bindgen::closure::Closure::<dyn Fn()>::new(check);
    let listen = |target: &web_sys::EventTarget, event: &str| {
        if let Err(error) =
            target.add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
        {
            tracing::warn!(?error, event, "could not listen for network changes");
        }
    };
    for event in ["online", "offline", "pageshow"] {
        listen(&window, event);
    }
    if let Some(document) = &document {
        listen(document, "visibilitychange");
    }
    // The engine lives as long as the page, so the listener does too.
    listener.forget();
}
