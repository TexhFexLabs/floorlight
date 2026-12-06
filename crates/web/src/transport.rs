//! The browser's WebSocket to the hub (wasm32 only, P3.3.2). The page's own origin is
//! the hub, so the browser sends the pairing cookie with the upgrade; the hub checks the
//! `Origin` (review focus 1).
//!
//! Messages flow between the socket and the shell's in-process [`ServerEnd`]: received
//! frames are pushed into it (which wakes the shell for one redraw), and the host pumps
//! the UI's messages out on [`WsLink::pump`].

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[cfg(not(feature = "demo-site"))]
pub use ws::WsLink;

#[cfg(not(feature = "demo-site"))]
mod ws {
    use std::cell::RefCell;
    use std::rc::Rc;

    use floorlight_core::ServerEnd;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;
    use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

    use crate::bridge::{AfterClose, HubBridge, deliver, must_pair_again};

    struct Inner {
        bridge: HubBridge,
        server: Rc<ServerEnd>,
        url: String,
        ws: Option<WebSocket>,
        on_open: Option<Closure<dyn FnMut()>>,
        on_message: Option<Closure<dyn FnMut(MessageEvent)>>,
        on_close: Option<Closure<dyn FnMut(CloseEvent)>>,
        retry: Option<Closure<dyn FnMut()>>,
        /// Checks every few seconds whether the hub went silent (review I6).
        watchdog: Option<Closure<dyn FnMut()>>,
    }

    /// How often the link checks for a silent hub.
    const WATCHDOG_MS: i32 = 5_000;

    fn now_ms() -> f64 {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(0.0, |p| p.now())
    }

    pub struct WsLink {
        inner: Rc<RefCell<Inner>>,
    }

    fn to_ui(server: &ServerEnd, msg: floorlight_protocol::ServerMsg) {
        if let Err(e) = server.send(msg) {
            web_sys::console::warn_1(&format!("floorlight: dropped a hub message: {e}").into());
        }
    }

    impl WsLink {
        /// Starts connecting to `url`; reconnects by itself.
        /// `identity` is an HA panel browser's id and user agent (P10.3.2).
        pub fn connect(
            url: String,
            server: Rc<ServerEnd>,
            seed: u64,
            identity: Option<([u8; 16], String)>,
        ) -> Self {
            let mut bridge = HubBridge::new(seed);
            if let Some((browser, agent)) = identity {
                bridge = bridge.with_identity(browser, &agent);
            }
            to_ui(&server, bridge.connecting());
            let inner = Rc::new(RefCell::new(Inner {
                bridge,
                server,
                url,
                ws: None,
                on_open: None,
                on_message: None,
                on_close: None,
                retry: None,
                watchdog: None,
            }));
            open(&inner);
            let me = Rc::downgrade(&inner);
            let watchdog = Closure::<dyn FnMut()>::new(move || {
                let Some(inner) = me.upgrade() else { return };
                if !inner.borrow().bridge.stale(now_ms()) {
                    return;
                }
                web_sys::console::warn_1(&"floorlight: the hub went silent; reconnecting".into());
                // a dead TCP connection may take minutes to report its close: detach it and
                // reconnect at once
                drop_socket(&inner);
                schedule_retry(&inner);
            });
            if let Some(w) = web_sys::window()
                && let Err(e) = w.set_interval_with_callback_and_timeout_and_arguments_0(
                    watchdog.as_ref().unchecked_ref(),
                    WATCHDOG_MS,
                )
            {
                web_sys::console::error_1(&e);
            }
            inner.borrow_mut().watchdog = Some(watchdog);
            // back in a tab that was hidden (a laptop lid, another HA page): reconnect now
            // instead of waiting for backoff or the throttled watchdog; HA has usually renewed
            // the panel session by then
            let me = Rc::downgrade(&inner);
            let on_visible = Closure::<dyn FnMut()>::new(move || {
                let Some(inner) = me.upgrade() else { return };
                let hidden = web_sys::window()
                    .and_then(|w| w.document())
                    .is_some_and(|d| d.hidden());
                if hidden {
                    return;
                }
                let (is_final, is_open, stale) = {
                    let i = inner.borrow();
                    (
                        i.bridge.is_final(),
                        i.bridge.is_open(),
                        i.bridge.stale(now_ms()),
                    )
                };
                if is_final {
                    return;
                }
                if !is_open {
                    open(&inner);
                } else if stale {
                    web_sys::console::warn_1(
                        &"floorlight: tab resumed with a stale socket; reconnecting".into(),
                    );
                    drop_socket(&inner);
                    let _ = inner.borrow_mut().bridge.closed();
                    open(&inner);
                }
            });
            if let Some(d) = web_sys::window().and_then(|w| w.document()) {
                d.set_onvisibilitychange(Some(on_visible.as_ref().unchecked_ref()));
            }
            // the page keeps the link for its lifetime
            on_visible.forget();
            Self { inner }
        }

        /// Sends the UI's queued messages.
        pub fn pump(&self) {
            let inner = self.inner.borrow();
            while let Some(msg) = inner.server.try_recv() {
                if let Some(reply) = inner.bridge.offline_reply(&msg) {
                    to_ui(&inner.server, reply);
                } else if let (Some(bytes), Some(ws)) = (inner.bridge.outgoing(&msg), &inner.ws)
                    && let Err(e) = ws.send_with_u8_array(&bytes)
                {
                    web_sys::console::warn_1(&e);
                }
            }
        }
    }

    fn open(inner: &Rc<RefCell<Inner>>) {
        let url = inner.borrow().url.clone();
        let ws = match WebSocket::new(&url) {
            Ok(ws) => ws,
            Err(e) => {
                // only a malformed URL fails here; retrying cannot help
                web_sys::console::error_1(&e);
                return;
            }
        };
        ws.set_binary_type(BinaryType::Arraybuffer);

        let me = Rc::downgrade(inner);
        let on_open = Closure::<dyn FnMut()>::new(move || {
            let Some(inner) = me.upgrade() else { return };
            // a connected socket proves the session is valid again: reset consecutive 401 count
            AUTH_FAILURES.with(|f| f.set(0));
            let mut i = inner.borrow_mut();
            let hello = i.bridge.opened(now_ms());
            // an HA panel browser names its device right after the greeting (P10.3.2)
            let frames = std::iter::once(hello).chain(i.bridge.identify());
            if let Some(ws) = &i.ws {
                for frame in frames {
                    if let Err(e) = ws.send_with_u8_array(&frame) {
                        web_sys::console::warn_1(&e);
                        break;
                    }
                }
            }
        });
        let me = Rc::downgrade(inner);
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
            let Some(inner) = me.upgrade() else { return };
            let Ok(buf) = ev.data().dyn_into::<js_sys::ArrayBuffer>() else {
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
            let mut i = inner.borrow_mut();
            match i.bridge.frame(&bytes, now_ms()) {
                Ok(msg) if !i.bridge.wanted(&msg) => {}
                Ok(msg) => {
                    if let floorlight_protocol::ServerMsg::House { doc, .. } = &msg {
                        cache_house(doc);
                    }
                    if !deliver(&i.server, msg) {
                        // a lost message leaves the replica wrong: reconnect to resync (M2)
                        drop(i);
                        web_sys::console::warn_1(
                            &"floorlight: the UI fell behind; reconnecting".into(),
                        );
                        drop_socket(&inner);
                        schedule_retry(&inner);
                    } else if i.bridge.is_final() {
                        // another protocol version: the UI shows the hub's message (M3)
                        drop(i);
                        drop_socket(&inner);
                        schedule_retry(&inner);
                    }
                }
                Err(e) => {
                    web_sys::console::error_1(&format!("floorlight: bad hub frame: {e}").into());
                    if let Some(ws) = &i.ws {
                        let _ = ws.close();
                    }
                }
            }
        });
        let me = Rc::downgrade(inner);
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |_ev: CloseEvent| {
            if let Some(inner) = me.upgrade() {
                schedule_retry(&inner);
            }
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        let mut i = inner.borrow_mut();
        if let Some(old) = i.ws.take() {
            old.set_onopen(None);
            old.set_onmessage(None);
            old.set_onclose(None);
        }
        i.ws = Some(ws);
        i.on_open = Some(on_open);
        i.on_message = Some(on_message);
        i.on_close = Some(on_close);
    }

    /// Detaches and closes the socket; its close event no longer reaches the link.
    fn drop_socket(inner: &Rc<RefCell<Inner>>) {
        if let Some(ws) = inner.borrow_mut().ws.take() {
            ws.set_onopen(None);
            ws.set_onmessage(None);
            ws.set_onclose(None);
            let _ = ws.close();
        }
    }

    /// The `sessionStorage` key of the last reload for a protocol mismatch.
    const RELOAD_KEY: &str = "floorlight-version-reload";

    /// A protocol mismatch: loads the page again (the hub serves the matching client) unless
    /// that happened within the last minute ([`crate::bridge::reload_for_new_hub`]).
    fn reload_page_for_new_hub() -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let now = js_sys::Date::now();
        let storage = window.session_storage().ok().flatten();
        let last = storage
            .as_ref()
            .and_then(|s| s.get_item(RELOAD_KEY).ok().flatten())
            .and_then(|v| v.parse::<f64>().ok());
        if !crate::bridge::reload_for_new_hub(last, now) {
            return false;
        }
        if let Some(s) = &storage {
            let _ = s.set_item(RELOAD_KEY, &now.to_string());
        }
        web_sys::console::warn_1(&"floorlight: the hub was updated; loading the new client".into());
        window.location().reload().is_ok()
    }

    /// Tells the UI and tries again after the backoff delay (unless the close was final).
    fn schedule_retry(inner: &Rc<RefCell<Inner>>) {
        let after = inner.borrow_mut().bridge.closed();
        let retry = match after {
            AfterClose::Stop { to_ui: msg } => {
                if reload_page_for_new_hub() {
                    return;
                }
                to_ui(&inner.borrow().server, msg);
                return;
            }
            AfterClose::Retry(r) => r,
        };
        to_ui(&inner.borrow().server, retry.to_ui);
        if retry.check_auth {
            check_pairing();
        }
        let me = Rc::downgrade(inner);
        let cb = Closure::<dyn FnMut()>::new(move || {
            // the tab's return may have reconnected already (or a version mismatch stopped it)
            if let Some(inner) = me.upgrade() {
                let need = {
                    let i = inner.borrow();
                    !i.bridge.is_open() && !i.bridge.is_final()
                };
                if need {
                    open(&inner);
                }
            }
        });
        if let Some(w) = web_sys::window() {
            let ms = i32::try_from(retry.delay_ms).unwrap_or(i32::MAX);
            if let Err(e) = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                ms,
            ) {
                web_sys::console::error_1(&e);
            }
        }
        inner.borrow_mut().retry = Some(cb);
    }

    /// Keeps the hub's house for the next start (P8.13.3).
    fn cache_house(doc: &str) {
        if crate::bridge::should_cache(doc)
            && let Some(st) = crate::host::local_storage()
            && let Err(e) = st.set_item(crate::bridge::HOUSE_CACHE_KEY, doc)
        {
            web_sys::console::warn_1(&e);
        }
    }

    thread_local! {
        /// Failed `/auth` checks in a row (the HA panel's session, 1.1.0).
        static AUTH_FAILURES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    /// The `sessionStorage` key of the last whole-page reload for an expired HA session.
    const TOP_RELOAD_KEY: &str = "floorlight-ingress-reload";

    /// Asks `GET /auth` whether this browser is still paired; on `401` (revoked, or the
    /// cookie expired) the page goes to `/pair`. A network error means the hub is down: the
    /// link keeps retrying (review M3).
    fn check_pairing() {
        let Some(window) = web_sys::window() else {
            return;
        };
        let path = window.location().pathname().unwrap_or_default();
        let failures = AUTH_FAILURES.with(|f| f.get());
        let answer = wasm_bindgen_futures::JsFuture::from(
            window.fetch_with_str(&crate::bridge::page_url(&path, "auth")),
        );
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(res) = answer.await else { return };
            let status = js_sys::Reflect::get(&res, &JsValue::from_str("status"))
                .ok()
                .and_then(|s| s.as_f64())
                .unwrap_or(0.0);
            let Some(w) = web_sys::window() else { return };
            let path = w.location().pathname().unwrap_or_default();
            let storage = w.session_storage().ok().flatten();
            let last = storage
                .as_ref()
                .and_then(|s| s.get_item(TOP_RELOAD_KEY).ok().flatten())
                .and_then(|v| v.parse::<f64>().ok());
            let failures = if must_pair_again(status as u16) {
                failures + 1
            } else {
                0
            };
            AUTH_FAILURES.with(|f| f.set(failures));
            match crate::bridge::auth_action(
                status as u16,
                &path,
                failures,
                last,
                js_sys::Date::now(),
            ) {
                crate::bridge::AuthAction::Retry => {}
                crate::bridge::AuthAction::Pair => {
                    web_sys::console::warn_1(
                        &"floorlight: this browser is no longer paired".into(),
                    );
                    let _ = w
                        .location()
                        .set_href(&crate::bridge::page_url(&path, "pair"));
                }
                crate::bridge::AuthAction::ReloadTop => {
                    web_sys::console::warn_1(
                        &"floorlight: the Home Assistant panel session expired; reloading".into(),
                    );
                    if let Some(s) = &storage {
                        let _ = s.set_item(TOP_RELOAD_KEY, &js_sys::Date::now().to_string());
                    }
                    // the panel is same-origin with HA's frontend; fall back to this frame
                    match w.top().ok().flatten() {
                        Some(top) => {
                            let _ = top.location().reload();
                        }
                        None => {
                            let _ = w.location().reload();
                        }
                    }
                }
            }
        });
    }
} // mod ws

/// Offers `doc` as a file download (a conflicting save, P3.1.4). Returns the file name.
pub fn download(name: &str, doc: &str) -> Result<String, String> {
    let fail = |e: JsValue| format!("{e:?}");
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let parts = js_sys::Array::of1(&JsValue::from_str(doc));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("application/octet-stream");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(fail)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(fail)?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(fail)?
        .dyn_into()
        .map_err(|_| "not an anchor".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(name.to_owned())
}

/// Offers `bytes` as a download named `name` (bundles, P6.1.2).
pub fn download_bytes(name: &str, bytes: &[u8]) -> Result<String, String> {
    let fail = |e: JsValue| format!("{e:?}");
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&array);
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("application/octet-stream");
    let blob =
        web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(fail)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(fail)?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(fail)?
        .dyn_into()
        .map_err(|_| "not an anchor".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(name.to_owned())
}
