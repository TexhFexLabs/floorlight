//! The browser host (wasm32 only): winit's web event loop on a canvas, the wgpu surface,
//! egui-winit input and the clock (`performance.now()`).
//!
//! Frames come only from `Window::request_redraw`, which winit maps to one
//! `requestAnimationFrame`; idle means no rAF and no timer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use floorlight_core::{ServerEnd, Waker, in_proc_pair};
use floorlight_render::{GpuContext, GpuOptions, MAX_ASSET_TEXTURE, OrbitCamera, gpu};
use floorlight_ui::app::input::{self, WindowAction};
use floorlight_ui::app::state::{bounds_or_default, home_pose};
use floorlight_ui::app::{AppState, Host, Scene, Shell, UiState};
use floorlight_ui::{I18n, language_from_locale};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys};
use winit::window::{Window, WindowId};

#[cfg(not(feature = "demo-site"))]
use crate::bridge::ws_url;
#[cfg(not(feature = "demo-site"))]
use crate::mock::MockCore;
use crate::query_param;
#[cfg(not(feature = "demo-site"))]
use crate::transport::WsLink;
use crate::transport::download;
use crate::{
    BackendChoice, FrameClock, backend_choice, gallery_flag, gallery_objects_flag, stats_flag,
};

/// Where the shell's messages go.
enum Backend {
    /// `?demo`: the minimal scripted core for local dev screenshots.
    #[cfg(not(feature = "demo-site"))]
    Demo(MockCore),
    /// Static browser demo site (`demo-site` feature): full two-storey demo house,
    /// sans-io DemoSource, 24 h history, themes and in-RAM editor.
    #[cfg(feature = "demo-site")]
    DemoSite(crate::demo_core::DemoCore),
    #[cfg(not(feature = "demo-site"))]
    Hub(WsLink),
}

/// No house until the hub sends its own (rev 0 = not known yet).
#[cfg(not(feature = "demo-site"))]
fn empty_house() -> floorlight_house::House {
    floorlight_house::House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: floorlight_house::model::SCHEMA_VERSION,
        name: String::new(),
        north_deg: 0.0,
        units: Default::default(),
        floors: Vec::new(),
        views: Vec::new(),
        triggers: Vec::new(),
    }
}

/// Messages into the winit loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WebEvent {
    /// Server messages wait in the client end.
    Wake,
    /// Client messages wait for the hub (or the demo core).
    Pump,
    /// The GPU setup finished (the result is in `WebApp::gpu`).
    GpuReady,
    /// A picked file was read (P6.1.1): one frame takes it.
    FilePicked,
    /// A browser `paste` event queued an `egui::Event::Paste` (F13).
    ClipboardPaste,
    /// The browser went back (`popstate`, ADR 0061): the shell closes a layer or goes back
    /// a page.
    HistoryBack,
    /// Periodic simulated sensor tick in the static browser demo.
    #[cfg(feature = "demo-site")]
    DemoTick,
}

struct ProxyWaker(EventLoopProxy<WebEvent>, WebEvent);

impl Waker for ProxyWaker {
    fn wake(&self) {
        // fails only once the loop has exited
        let _ = self.0.send_event(self.1);
    }
}

type GpuSlot = Rc<RefCell<Option<Result<(GpuContext, wgpu::Surface<'static>), String>>>>;

fn console_error(msg: &str) {
    web_sys::console::error_1(&msg.into());
}

fn console_log(msg: &str) {
    web_sys::console::log_1(&msg.into());
}

/// Milliseconds from the page's time origin (`performance.now()`), sub-millisecond.
fn perf_now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

/// Starts the client on the canvas with this id. Called once from `index.html`.
#[wasm_bindgen]
pub fn start(canvas_id: &str) -> Result<(), JsValue> {
    // a panic message instead of "unreachable executed"
    std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let canvas: HtmlCanvasElement = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| format!("no element #{canvas_id}"))?
        .dyn_into()
        .map_err(|_| format!("#{canvas_id} is not a canvas"))?;
    let query = window.location().search().unwrap_or_default();
    let system = language_from_locale(&window.navigator().language().unwrap_or_default());
    // In the static demo site, ignore localStorage so every browser reload starts fresh;
    // `?lang=en|de` picks the language for links and recordings (ADR 0053).
    #[cfg(feature = "demo-site")]
    let lang = query_param(&query, "lang")
        .and_then(|l| {
            floorlight_ui::i18n::LANGUAGES
                .iter()
                .copied()
                .find(|x| x.eq_ignore_ascii_case(l))
        })
        .unwrap_or(system);
    #[cfg(not(feature = "demo-site"))]
    let lang = local_storage()
        .and_then(|s| s.get_item(PREFS_KEY).ok().flatten())
        .and_then(|t| floorlight_ui::app::settings::DeviceSettings::parse_pairs(&t).language)
        .and_then(|l| {
            floorlight_ui::i18n::LANGUAGES
                .iter()
                .copied()
                .find(|x| *x == l)
        })
        .unwrap_or(system);

    let event_loop = EventLoop::<WebEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let proxy = event_loop.create_proxy();
    let (server, client) = in_proc_pair(
        Arc::new(ProxyWaker(proxy.clone(), WebEvent::Pump)),
        Arc::new(ProxyWaker(proxy.clone(), WebEvent::Wake)),
        256,
    );
    let server = Rc::new(server);
    #[cfg(feature = "demo-site")]
    let (house, geometry, rev, backend, hub_ui) = {
        let house = floorlight_house::from_ron_str(crate::demo_core::DEMO_HOUSE_RON)
            .map_err(|e| e.to_string())?;
        let geometry = floorlight_house::build_geometry(&house).map_err(|e| e.to_string())?;
        let now_ms = js_sys::Date::now() as u64;
        let palettes = floorlight_ui::ds::gallery::builtin_palettes();
        let core = crate::demo_core::DemoCore::new(&house, palettes, now_ms);
        (house, geometry, 1u64, Backend::DemoSite(core), true)
    };
    #[cfg(not(feature = "demo-site"))]
    let (house, geometry, rev, backend, hub_ui) = {
        // `?demo`: a scripted house without a hub (development and screenshots); otherwise
        // the house and every state come from the hub that served this page
        let demo = query_param(&query, "demo").is_some();
        let (house, geometry, rev) = if demo {
            let house = floorlight_house::from_ron_str(include_str!(
                "../../../examples/houses/minimal.ron"
            ))
            .map_err(|e| e.to_string())?;
            let geometry = floorlight_house::build_geometry(&house).map_err(|e| e.to_string())?;
            (house, geometry, 1)
        } else {
            // the last house from this browser's cache shows at once (a panel that HA mounts
            // again after navigation, P8.13.3); rev 0, so the hub's house replaces it
            let storage = local_storage();
            let cached = storage
                .as_ref()
                .and_then(|s| s.get_item(crate::bridge::HOUSE_CACHE_KEY).ok().flatten());
            let (house, geometry) = match crate::bridge::cached_house(cached.as_deref()) {
                Some(found) => found,
                None => {
                    // a cache that no longer builds would block every start (Q-WEB-2)
                    if cached.is_some()
                        && let Some(s) = &storage
                    {
                        tracing::warn!("dropping a cached house that no longer builds");
                        let _ = s.remove_item(crate::bridge::HOUSE_CACHE_KEY);
                    }
                    let house = empty_house();
                    let geometry =
                        floorlight_house::build_geometry(&house).map_err(|e| e.to_string())?;
                    (house, geometry)
                }
            };
            (house, geometry, 0)
        };
        let backend = if demo {
            Backend::Demo(MockCore::new(&house, rev))
        } else {
            let location = window.location();
            let pathname = location.pathname().unwrap_or_default();
            let url = ws_url(
                &location.protocol().unwrap_or_default(),
                &location.host().unwrap_or_default(),
                &pathname,
            );
            let seed = (js_sys::Math::random() * u64::MAX as f64) as u64;
            let identity = crate::bridge::is_ingress(&pathname)
                .then(|| panel_identity(&window))
                .flatten();
            Backend::Hub(WsLink::connect(url, server.clone(), seed, identity))
        };
        (house, geometry, rev, backend, !demo)
    };
    let mut state = AppState::new(OrbitCamera::framing(bounds_or_default(&house)));
    if let Some(pose) = home_pose(&house, 0) {
        state.camera.set_home_pose(pose);
    }
    let mut ui = UiState::new(I18n::new(lang));
    // admins manage the hub from here too; the hub checks every message's role
    ui.hub = hub_ui;
    // `?stats=1`: frame-time p95 of the last 300 frames and the graphics API (P3.3.4)
    if gallery_flag(&query) {
        let mut g = floorlight_ui::ds::gallery::Gallery::default();
        if gallery_objects_flag(&query) {
            g.set_page(floorlight_ui::ds::gallery::GalleryPage::Objects);
        }
        ui.gallery = Some(g);
    }
    if stats_flag(&query) {
        ui.hud.visible = true;
        ui.stats_window = Some(300);
    }
    let nav = window.navigator();
    let ua = nav.user_agent().unwrap_or_default();
    let plat = js_sys::Reflect::get(&nav, &JsValue::from_str("platform"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();
    let browser_os = crate::detect_browser_os(&ua, &plat);

    let mut shell = Shell::new(
        state,
        client,
        Scene {
            house,
            geometry,
            rev,
        },
        ui,
    );
    // a deep link in the address (`?page=&room=&show=&view=`, ADR 0061)
    if let Some(link) = crate::deep_link(&query) {
        shell.open_deep_link(link);
    }
    // Tell egui the browser's host OS so Cmd+A/C/V/X/Z work natively on macOS/iOS
    // instead of falling back to Unknown (Ctrl-only) on wasm32 (F13).
    shell.egui_ctx().set_os(to_egui_os(browser_os));
    // the demo site turns the house when idle; `?tour` plays the recorded tour (ADR 0053)
    #[cfg(feature = "demo-site")]
    shell.set_showcase(
        if query_param(&query, "tour").is_some() {
            floorlight_ui::showcase::Mode::Tour
        } else {
            floorlight_ui::showcase::Mode::Idle
        },
        0,
    );
    let app = WebApp {
        shell,
        host: WebHost {
            window: None,
            egui: None,
            canvas,
            picked: Rc::new(std::cell::RefCell::new(None)),
            house_file: Rc::new(std::cell::RefCell::new(None)),
            pending_egui_events: Rc::new(RefCell::new(Vec::new())),
            local_clipboard: Rc::new(RefCell::new(String::new())),
            last_dom_paste_ms: Rc::new(Cell::new(-1.0)),
            proxy: proxy.clone(),
            before_unload: None,
            #[cfg(feature = "demo-site")]
            memory_settings: floorlight_ui::app::settings::DeviceSettings::default(),
            touch: detect_touch(),
        },
        backend,
        server,
        proxy,
        gpu: Rc::new(RefCell::new(None)),
        backends: backend_choice(&query),
        start: perf_now(),
        gpu_started: false,
        frames: FrameClock::default(),
        is_mac: browser_os.is_mac(),
        modifiers: winit::keyboard::ModifiersState::empty(),
        _dom_listeners: Vec::new(),
    };
    event_loop.spawn_app(app);
    Ok(())
}

fn to_egui_os(os: crate::BrowserOs) -> egui::os::OperatingSystem {
    use egui::os::OperatingSystem;
    match os {
        crate::BrowserOs::Mac => OperatingSystem::Mac,
        crate::BrowserOs::Ios => OperatingSystem::IOS,
        crate::BrowserOs::Windows => OperatingSystem::Windows,
        crate::BrowserOs::Android => OperatingSystem::Android,
        crate::BrowserOs::Linux => OperatingSystem::Nix,
        crate::BrowserOs::Unknown => OperatingSystem::Unknown,
    }
}

/// The `localStorage` item that holds the viewer preferences (`k=v;k=v`).
#[cfg(not(feature = "demo-site"))]
const PREFS_KEY: &str = "floorlight.prefs";

#[cfg(not(feature = "demo-site"))]
pub(crate) fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// An HA panel browser's device id (kept in `localStorage`, ADR 0054) and user agent.
/// `None` without storage or randomness: the session then uses the defaults (P10.3.2).
#[cfg(not(feature = "demo-site"))]
fn panel_identity(window: &web_sys::Window) -> Option<([u8; 16], String)> {
    use crate::bridge::{BROWSER_ID_KEY, BrowserId, browser_id, browser_id_hex};
    let storage = local_storage();
    let stored = storage
        .as_ref()
        .map(|s| s.get_item(BROWSER_ID_KEY).ok().flatten());
    let mut fresh = [0u8; 16];
    let random = window
        .crypto()
        .and_then(|c| c.get_random_values_with_u8_array(&mut fresh))
        .is_ok();
    let id = match browser_id(stored.as_ref().map(|s| s.as_deref()), fresh) {
        BrowserId::Known(id) => id,
        // a fresh id that cannot be kept would make a new device on every load
        BrowserId::New(id) if random => {
            let st = storage?;
            st.set_item(BROWSER_ID_KEY, &browser_id_hex(&id)).ok()?;
            id
        }
        BrowserId::New(_) | BrowserId::Unavailable => return None,
    };
    let agent = window.navigator().user_agent().unwrap_or_default();
    Some((id, agent))
}

/// Private windows may refuse storage: the settings then last for this page only.
#[cfg(not(feature = "demo-site"))]
fn store_settings(s: &floorlight_ui::app::settings::DeviceSettings) {
    if let Some(st) = local_storage()
        && let Err(e) = st.set_item(PREFS_KEY, &s.to_pairs())
    {
        console_error(&format!("cannot store the device settings: {e:?}"));
    }
}

struct WebHost {
    window: Option<Arc<Window>>,
    egui: Option<egui_winit::State>,
    canvas: HtmlCanvasElement,
    /// A file the browser read for the settings (themes, bundles).
    picked: Rc<std::cell::RefCell<Option<floorlight_ui::app::host::PickedFile>>>,
    /// A house file the browser read for "Import a house" (1.0.2): its name and bytes,
    /// `None` bytes when it was too large.
    house_file: HouseSlot,
    /// Clipboard events queued by DOM listeners / shortcuts for the next egui frame (F13).
    pending_egui_events: Rc<RefCell<Vec<egui::Event>>>,
    /// Fallback in-tab clipboard if the browser blocks clipboard writes/reads (F13).
    local_clipboard: Rc<RefCell<String>>,
    /// Timestamp of the last native DOM `paste` event so we can fall back to
    /// `navigator.clipboard.readText()` on browsers (Safari on `<canvas>`) that suppress it.
    last_dom_paste_ms: Rc<Cell<f64>>,
    proxy: EventLoopProxy<WebEvent>,
    /// The `beforeunload` handler while a settings form has unsaved edits (P10.5.1).
    before_unload: Option<Closure<dyn FnMut(web_sys::Event)>>,
    /// Ephemeral settings for the static browser demo (discarded on browser reload).
    #[cfg(feature = "demo-site")]
    memory_settings: floorlight_ui::app::settings::DeviceSettings,
    /// A phone or small tablet: the Mobile quality tier (ADR 0065).
    touch: bool,
}

/// Whether the browser runs on a phone or small tablet (ADR 0065): a coarse primary
/// pointer, touch points, and a short screen side below 900 CSS pixels.
fn detect_touch() -> bool {
    let Some(w) = web_sys::window() else {
        return false;
    };
    let coarse = w
        .match_media("(pointer: coarse)")
        .ok()
        .flatten()
        .is_some_and(|m| m.matches());
    let points = u32::try_from(w.navigator().max_touch_points()).unwrap_or(0);
    let short = w
        .screen()
        .ok()
        .map(|s| s.width().unwrap_or(0).min(s.height().unwrap_or(0)))
        .unwrap_or(0);
    floorlight_render::touch_tier(coarse, points, short as f32)
}

type HouseSlot = Rc<std::cell::RefCell<Option<(String, Option<Vec<u8>>)>>>;

/// The largest house file the web panel reads (a floorlight house is a few hundred KB).
const HOUSE_FILE_MAX: usize = 16 << 20;

impl Host for WebHost {
    fn page_changed(&mut self, query: &str) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let search = window.location().search().unwrap_or_default();
        let url = floorlight_ui::app::router::with_page_param(&search, query);
        if url != search
            && let Ok(h) = window.history()
        {
            let _ = h.replace_state_with_url(&JsValue::from_str("floorlight"), "", Some(&url));
        }
    }

    fn touch_device(&self) -> bool {
        self.touch
    }

    fn reload_page(&mut self) -> bool {
        // an admin's Reload (P10.5.4): the page loads house, settings and theme anew
        web_sys::window().is_some_and(|w| w.location().reload().is_ok())
    }

    fn set_unsaved(&mut self, dirty: bool) {
        let Some(window) = web_sys::window() else {
            return;
        };
        if dirty {
            // the browser asks before it leaves or reloads the page (P10.5.1)
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
                e.prevent_default();
                // older engines ask only when `returnValue` is set
                let _ = js_sys::Reflect::set(&e, &"returnValue".into(), &"".into());
            });
            window.set_onbeforeunload(Some(cb.as_ref().unchecked_ref()));
            self.before_unload = Some(cb);
        } else {
            window.set_onbeforeunload(None);
            self.before_unload = None;
        }
    }

    fn request_redraw(&mut self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn egui_input(&mut self) -> egui::RawInput {
        let mut raw = match (&mut self.egui, &self.window) {
            (Some(s), Some(w)) => s.take_egui_input(w),
            _ => egui::RawInput::default(),
        };
        raw.events
            .extend(self.pending_egui_events.borrow_mut().drain(..));
        raw
    }

    fn egui_output(&mut self, output: egui::PlatformOutput) {
        // egui-winit on wasm32 only keeps an in-memory string; mirror CopyText to the
        // browser's real clipboard too (F13).
        for cmd in &output.commands {
            if let egui::OutputCommand::CopyText(text) = cmd
                && !text.is_empty()
            {
                *self.local_clipboard.borrow_mut() = text.clone();
                write_browser_clipboard(&self.canvas, text);
            }
        }
        if let (Some(s), Some(w)) = (&mut self.egui, &self.window) {
            s.handle_platform_output(w, output);
        }
    }

    fn recreate_surface(&mut self, instance: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        instance
            .create_surface(wgpu::SurfaceTarget::Canvas(self.canvas.clone()))
            .map_err(|e| console_error(&format!("cannot recreate the surface: {e}")))
            .ok()
    }

    fn unix_ms(&self) -> u64 {
        js_sys::Date::now() as u64
    }

    fn prefs(&mut self) -> floorlight_ui::app::DevicePrefs {
        #[cfg(feature = "demo-site")]
        {
            self.memory_settings.prefs.clone()
        }
        #[cfg(not(feature = "demo-site"))]
        {
            local_storage()
                .and_then(|s| s.get_item(PREFS_KEY).ok().flatten())
                .map(|t| floorlight_ui::app::DevicePrefs::parse_pairs(&t))
                .unwrap_or_default()
        }
    }

    fn set_prefs(&mut self, prefs: &floorlight_ui::app::DevicePrefs) {
        #[cfg(feature = "demo-site")]
        {
            self.memory_settings.prefs = prefs.clone();
        }
        #[cfg(not(feature = "demo-site"))]
        {
            // the other device settings share the key: keep them
            let mut all = self.device_settings();
            all.prefs = prefs.clone();
            store_settings(&all);
        }
    }

    fn process_info(&self) -> floorlight_ui::app::settings::ProcessInfo {
        let window = web_sys::window();
        let hub = window.as_ref().and_then(|w| w.location().host().ok());
        let lang = window
            .and_then(|w| w.navigator().language())
            .map_or("en", |l| language_from_locale(&l));
        floorlight_ui::app::settings::ProcessInfo {
            role: floorlight_ui::app::settings::ProcessRole::Web,
            hub,
            version: env!("CARGO_PKG_VERSION"),
            restart_supported: false,
            system_language: lang,
            keyring: false,
            pair_base: web_sys::window().and_then(|w| w.location().origin().ok()),
            hostname: "floorlight".into(),
        }
    }

    fn device_settings(&mut self) -> floorlight_ui::app::settings::DeviceSettings {
        #[cfg(feature = "demo-site")]
        {
            self.memory_settings.clone()
        }
        #[cfg(not(feature = "demo-site"))]
        {
            local_storage()
                .and_then(|s| s.get_item(PREFS_KEY).ok().flatten())
                .map(|t| floorlight_ui::app::settings::DeviceSettings::parse_pairs(&t))
                .unwrap_or_default()
        }
    }

    fn set_device_settings(
        &mut self,
        s: &floorlight_ui::app::settings::DeviceSettings,
    ) -> Result<(), String> {
        s.validate().map_err(|e| e.key().to_owned())?;
        #[cfg(feature = "demo-site")]
        {
            self.memory_settings = s.clone();
        }
        #[cfg(not(feature = "demo-site"))]
        {
            store_settings(s);
        }
        Ok(())
    }

    /// A conflicting save becomes a download (P3.1.4).
    fn pick_file(&mut self, purpose: floorlight_ui::app::host::FilePurpose) {
        if let Err(e) = pick_file(purpose, self.picked.clone(), self.proxy.clone()) {
            console_error(&format!("cannot open the file picker: {e}"));
        }
    }

    /// "Import a house" (1.0.2): the browser's file picker for floorlight houses; Sweet
    /// Home 3D needs the native app (its importer is not in the web build).
    fn pick_import(&mut self) {
        let slot = self.house_file.clone();
        let proxy = self.proxy.clone();
        let deliver = move |name: String, bytes: Option<Vec<u8>>| {
            *slot.borrow_mut() = Some((name, bytes));
            let _ = proxy.send_event(WebEvent::FilePicked);
        };
        if let Err(e) = open_picker(".ron,.sh3", HOUSE_FILE_MAX, deliver) {
            console_error(&format!("cannot open the file picker: {e}"));
        }
    }

    fn take_import(&mut self) -> Option<Result<floorlight_house::import::Import, String>> {
        let (name, bytes) = self.house_file.borrow_mut().take()?;
        Some(match bytes {
            Some(b) => floorlight_house::import::import_bytes(&name, &b).map_err(|e| {
                if matches!(e, floorlight_house::import::ImportError::Unsupported(_))
                    && name.to_ascii_lowercase().ends_with(".sh3")
                {
                    "Sweet Home 3D plans are imported in the Mac or Linux app; here a floorlight house file (.ron)".to_owned()
                } else {
                    e.to_string()
                }
            }),
            None => Err(format!("{name} is too large to import")),
        })
    }

    fn take_file(&mut self) -> Option<floorlight_ui::app::host::PickedFile> {
        self.picked.borrow_mut().take()
    }

    fn save_file(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        crate::transport::download_bytes(name, &bytes).map(|_| ())
    }

    fn save_conflict(&mut self, doc: &str) -> Result<String, String> {
        let unix_s = js_sys::Date::now() as u64 / 1000;
        download(&format!("house-conflict-{unix_s}.ron"), doc)
    }
}

struct WebApp {
    shell: Shell,
    host: WebHost,
    backend: Backend,
    server: Rc<ServerEnd>,
    proxy: EventLoopProxy<WebEvent>,
    gpu: GpuSlot,
    backends: BackendChoice,
    start: f64,
    gpu_started: bool,
    frames: FrameClock,
    is_mac: bool,
    modifiers: winit::keyboard::ModifiersState,
    _dom_listeners: Vec<JsValue>,
}

/// Requests an adapter and device on the canvas: WebGPU first, then WebGL2. Limits are
/// the Pi limits capped by the adapter (`GpuContext::with_instance`).
async fn init_gpu(
    canvas: HtmlCanvasElement,
    choice: BackendChoice,
) -> Result<(GpuContext, wgpu::Surface<'static>), String> {
    let mut tries = Vec::with_capacity(2);
    if choice == BackendChoice::WebGpuThenWebGl2 && wgpu::util::is_browser_webgpu_supported().await
    {
        tries.push(wgpu::Backends::BROWSER_WEBGPU);
    }
    tries.push(wgpu::Backends::GL);
    let mut last = String::from("no backend tried");
    for backends in tries {
        let instance = gpu::create_instance(backends, None);
        let surface = match instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone())) {
            Ok(s) => s,
            Err(e) => {
                last = format!("{backends:?}: cannot create the surface: {e}");
                console_log(&last);
                continue;
            }
        };
        let opts = GpuOptions {
            backends,
            ..GpuOptions::default()
        };
        match GpuContext::with_instance(instance, opts, Some(&surface)).await {
            Ok(ctx) => return Ok((ctx, surface)),
            Err(e) => {
                last = format!("{backends:?}: {e}");
                console_log(&last);
            }
        }
    }
    Err(last)
}

impl WebApp {
    fn now_ms(&self) -> u64 {
        (perf_now() - self.start).max(0.0) as u64
    }

    fn gpu_ready(&mut self) {
        let Some(result) = self.gpu.borrow_mut().take() else {
            return;
        };
        let Some(window) = self.host.window.clone() else {
            return;
        };
        match result {
            Ok((gpu, surface)) => {
                self.shell.set_insets(safe_insets());
                console_log(&format!(
                    "floorlight: {} on {:?}, msaa {}, u32 indices {}",
                    gpu.info.name, gpu.info.backend, gpu.msaa, gpu.index_u32
                ));
                self.shell.ui.hud.backend = match gpu.info.backend {
                    wgpu::Backend::BrowserWebGpu => "WebGPU",
                    wgpu::Backend::Gl => "WebGL2",
                    _ => "other",
                };
                let size = window.inner_size();
                let scale = window.scale_factor();
                self.shell.attach_gfx(
                    gpu,
                    surface,
                    (size.width, size.height),
                    scale,
                    &mut self.host,
                );
            }
            Err(e) => console_error(&format!("floorlight: no usable GPU: {e}")),
        }
    }

    fn redraw(&mut self) {
        let now_ms = self.now_ms();
        if self.shell.redraw(now_ms, &mut self.host)
            && let Some(ms) = self.frames.presented(perf_now())
        {
            // the time between frames (review I7), not the CPU time of one
            self.shell.record_frame_ms(ms);
        }
    }
}

impl ApplicationHandler<WebEvent> for WebApp {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            let now_ms = self.now_ms();
            self.shell.timer(now_ms, &mut self.host);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu_started {
            return;
        }
        self.gpu_started = true;
        // Disable winit's blanket preventDefault so Cmd/Ctrl+V still triggers the browser's
        // synchronous native `paste` event; install_dom_listeners selectively prevents wheel,
        // touch, contextmenu and non-paste keys (F13).
        let attrs = Window::default_attributes()
            .with_title("floorlight")
            .with_canvas(Some(self.host.canvas.clone()))
            .with_prevent_default(false);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                console_error(&format!("floorlight: cannot use the canvas: {e}"));
                return;
            }
        };
        let mut egui_state = egui_winit::State::new(
            self.shell.egui_ctx().clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            None,
            Some(MAX_ASSET_TEXTURE as usize),
        );
        // Handle Copy/Cut/Paste via our browser clipboard bridge instead of egui-winit's
        // empty wasm32 in-memory stub (F13).
        egui_state.set_clipboard_shortcuts(false);
        self.host.egui = Some(egui_state);
        self.host.window = Some(window);
        self._dom_listeners = install_dom_listeners(
            &self.host.canvas,
            self.is_mac,
            self.host.pending_egui_events.clone(),
            self.host.local_clipboard.clone(),
            self.host.last_dom_paste_ms.clone(),
            self.proxy.clone(),
        );
        #[cfg(feature = "demo-site")]
        {
            let tick_proxy = self.proxy.clone();
            let cb = Closure::<dyn FnMut()>::new(move || {
                let _ = tick_proxy.send_event(WebEvent::DemoTick);
            });
            if let Some(w) = web_sys::window() {
                let _ = w.set_interval_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    floorlight_sources::demo::TICK_MS as i32,
                );
            }
            self._dom_listeners.push(cb.into_js_value());
        }
        let slot = self.gpu.clone();
        let proxy = self.proxy.clone();
        let canvas = self.host.canvas.clone();
        let choice = self.backends;
        wasm_bindgen_futures::spawn_local(async move {
            let result = init_gpu(canvas, choice).await;
            *slot.borrow_mut() = Some(result);
            let _ = proxy.send_event(WebEvent::GpuReady);
        });
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: WebEvent) {
        match event {
            WebEvent::Wake => {
                let now_ms = self.now_ms();
                self.shell.wake(now_ms, &mut self.host);
            }
            WebEvent::Pump => match &mut self.backend {
                #[cfg(not(feature = "demo-site"))]
                Backend::Demo(mock) => mock.pump(&self.server),
                #[cfg(feature = "demo-site")]
                Backend::DemoSite(demo) => demo.pump(&self.server, js_sys::Date::now() as u64),
                #[cfg(not(feature = "demo-site"))]
                Backend::Hub(link) => link.pump(),
            },
            #[cfg(feature = "demo-site")]
            WebEvent::DemoTick => {
                let Backend::DemoSite(demo) = &mut self.backend;
                demo.tick(&self.server, js_sys::Date::now() as u64);
            }
            WebEvent::GpuReady => self.gpu_ready(),
            WebEvent::FilePicked | WebEvent::ClipboardPaste => self.host.request_redraw(),
            WebEvent::HistoryBack => {
                let now_ms = self.now_ms();
                if self.shell.go_back(now_ms, &mut self.host) {
                    // re-arm the trap so the next back comes here again
                    history_trap();
                } else if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
                    // nothing left inside the app: let the browser leave it
                    let _ = h.back();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                self.modifiers = winit::keyboard::ModifiersState::empty();
            }
            WindowEvent::KeyboardInput { event: k, .. }
                if k.state == winit::event::ElementState::Pressed =>
            {
                if let Some(key_str) = key_label(k)
                    && let Some(action) = crate::clipboard_action(
                        self.is_mac,
                        self.modifiers.super_key(),
                        self.modifiers.control_key(),
                        self.modifiers.alt_key(),
                        self.modifiers.shift_key(),
                        key_str,
                    )
                {
                    match action {
                        crate::ClipboardAction::Copy => {
                            self.host
                                .pending_egui_events
                                .borrow_mut()
                                .push(egui::Event::Copy);
                            self.host.request_redraw();
                        }
                        crate::ClipboardAction::Cut => {
                            self.host
                                .pending_egui_events
                                .borrow_mut()
                                .push(egui::Event::Cut);
                            self.host.request_redraw();
                        }
                        crate::ClipboardAction::Paste => {
                            // Prefer the synchronous native DOM `paste` event; if the browser
                            // suppressed it (e.g. Safari on a focused `<canvas>`), fall back
                            // to `navigator.clipboard.readText()` / in-tab clipboard after
                            // the current keydown turn finishes.
                            let before = self.host.last_dom_paste_ms.get();
                            let last = self.host.last_dom_paste_ms.clone();
                            let pending = self.host.pending_egui_events.clone();
                            let local = self.host.local_clipboard.clone();
                            let proxy = self.proxy.clone();
                            wasm_bindgen_futures::spawn_local(async move {
                                // Yield one microtask so a synchronous DOM `paste` fires first.
                                let _ = wasm_bindgen_futures::JsFuture::from(
                                    js_sys::Promise::resolve(&JsValue::UNDEFINED),
                                )
                                .await;
                                if last.get() != before {
                                    return;
                                }
                                let text = read_browser_clipboard()
                                    .await
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| local.borrow().clone());
                                let text = text.replace("\r\n", "\n");
                                if !text.is_empty() {
                                    pending.borrow_mut().push(egui::Event::Paste(text));
                                    let _ = proxy.send_event(WebEvent::ClipboardPaste);
                                }
                            });
                        }
                    }
                    return;
                }
            }
            _ => {}
        }
        let consumed = match (&mut self.host.egui, &self.host.window) {
            (Some(s), Some(w)) if !matches!(event, WindowEvent::RedrawRequested) => {
                let r = s.on_window_event(w, &event);
                if r.repaint {
                    w.request_redraw();
                }
                r.consumed
            }
            _ => false,
        };
        let now_ms = self.now_ms();
        if matches!(event, WindowEvent::Resized(_)) {
            // a rotation changes the notch side (D23)
            self.shell.set_insets(safe_insets());
        }
        match input::window_event(&mut self.shell, &event, consumed, now_ms, &mut self.host) {
            WindowAction::Redraw => self.redraw(),
            WindowAction::Exit => event_loop.exit(),
            WindowAction::Nothing => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now_ms = self.now_ms();
        event_loop.set_control_flow(match self.shell.next_wake_ms() {
            Some(ms) => ControlFlow::wait_duration(core::time::Duration::from_millis(
                ms.saturating_sub(now_ms),
            )),
            None => ControlFlow::Wait,
        });
    }
}

/// The safe-area insets from the CSS variables `index.html` sets on `<body>` (D23).
fn safe_insets() -> floorlight_ui::app::shell::Insets {
    // Inside a frame (the Home Assistant panel through ingress, also in the Companion app)
    // the embedding page keeps clear of the notch and the home indicator already; adding
    // the insets again drew the big black bars above and below the app (owner E7).
    if in_frame() {
        return floorlight_ui::app::shell::Insets::default();
    }
    let read = || -> Option<[f32; 4]> {
        let window = web_sys::window()?;
        let body = window.document()?.body()?;
        let style = window.get_computed_style(&body).ok()??;
        let px = |name: &str| {
            style
                .get_property_value(name)
                .ok()
                .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        Some([
            px("--fl-safe-top"),
            px("--fl-safe-right"),
            px("--fl-safe-bottom"),
            px("--fl-safe-left"),
        ])
    };
    let [top, right, bottom, left] = read().unwrap_or_default();
    floorlight_ui::app::shell::Insets {
        top,
        right,
        bottom,
        left,
    }
}

/// Whether the client runs inside a frame (the HA ingress panel). A cross-origin parent
/// makes `window.top` unreadable, which also means a frame.
fn in_frame() -> bool {
    let Some(w) = web_sys::window() else {
        return false;
    };
    match w.top() {
        Ok(Some(top)) => !js_sys::Object::is(&top, &w),
        _ => true,
    }
}

/// Opens the browser's file picker; the read file lands in `slot` and one frame is asked
/// for (P6.1.1). Files over the purpose's limit are dropped with a console message.
fn pick_file(
    purpose: floorlight_ui::app::host::FilePurpose,
    slot: Rc<std::cell::RefCell<Option<floorlight_ui::app::host::PickedFile>>>,
    proxy: EventLoopProxy<WebEvent>,
) -> Result<(), String> {
    use floorlight_ui::app::host::{FilePurpose, PickedFile};
    let (accept, max) = match purpose {
        FilePurpose::Theme => (".toml", 64 * 1024),
        FilePurpose::Bundle => (".floorlight", floorlight_protocol::MAX_UPLOAD_BYTES),
        FilePurpose::Underlay => (".png,.jpg,.jpeg", floorlight_protocol::ASSET_MAX_UPLOAD),
    };
    open_picker(accept, max, move |name, bytes| {
        // the shell shows why a file was too large (phase 6 review I1)
        let too_large = bytes.is_none();
        *slot.borrow_mut() = Some(PickedFile {
            purpose,
            name,
            bytes: bytes.unwrap_or_default(),
            too_large,
        });
        let _ = proxy.send_event(WebEvent::FilePicked);
    })
}

/// The browser's file picker for `accept`: `deliver` gets the file's name and bytes, or
/// `None` bytes when it is larger than `max`.
fn open_picker(
    accept: &str,
    max: usize,
    deliver: impl Fn(String, Option<Vec<u8>>) + 'static,
) -> Result<(), String> {
    let fail = |e: JsValue| format!("{e:?}");
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let input: web_sys::HtmlInputElement = document
        .create_element("input")
        .map_err(fail)?
        .dyn_into()
        .map_err(|_| "not an input".to_string())?;
    input.set_type("file");
    input.set_accept(accept);
    let reader = input.clone();
    let deliver = Rc::new(deliver);
    let on_change = Closure::<dyn FnMut()>::new(move || {
        let Some(file) = reader.files().and_then(|l| l.get(0)) else {
            return;
        };
        let name = file.name();
        if file.size() > max as f64 {
            deliver(name, None);
            return;
        }
        let deliver = deliver.clone();
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                Ok(buf) => deliver(name, Some(js_sys::Uint8Array::new(&buf).to_vec())),
                Err(e) => console_error(&format!("cannot read the picked file: {e:?}")),
            }
        });
    });
    // the input lives as long as the page; the closure goes with it (review M9)
    input.set_onchange(Some(&on_change.into_js_value().unchecked_into()));
    input.click();
    Ok(())
}

/// Maps a winit key press to a short ASCII key name for clipboard shortcut matching (F13).
fn key_label(k: &winit::event::KeyEvent) -> Option<&str> {
    if let winit::keyboard::Key::Character(s) = &k.logical_key {
        return Some(s.as_str());
    }
    match k.physical_key {
        winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::KeyC) => Some("c"),
        winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::KeyX) => Some("x"),
        winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::KeyV) => Some("v"),
        _ => None,
    }
}

/// Installs selective `preventDefault` listeners on the canvas (keeping Cmd/Ctrl+V free so
/// the browser fires native DOM `paste` events) plus the `window` `paste` listener (F13).
fn install_dom_listeners(
    canvas: &HtmlCanvasElement,
    is_mac: bool,
    pending: Rc<RefCell<Vec<egui::Event>>>,
    local_clipboard: Rc<RefCell<String>>,
    last_dom_paste_ms: Rc<Cell<f64>>,
    proxy: EventLoopProxy<WebEvent>,
) -> Vec<JsValue> {
    let mut keep = Vec::new();
    let non_passive = web_sys::AddEventListenerOptions::new();
    non_passive.set_passive(false);

    // Wheel, touch and right-click must not scroll the host page or open a context menu.
    for ev_name in ["wheel", "touchstart", "touchmove", "contextmenu"] {
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
            e.prevent_default();
        });
        let js = cb.into_js_value();
        let _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
            ev_name,
            js.unchecked_ref(),
            &non_passive,
        );
        keep.push(js);
    }

    // Prevent browser defaults for keys handled by egui/floorlight, but leave Paste
    // (Cmd/Ctrl+V) and browser reload/DevTools alone so native `paste` fires synchronously.
    let keydown =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            if crate::should_prevent_keydown(
                is_mac,
                e.meta_key(),
                e.ctrl_key(),
                e.alt_key(),
                e.shift_key(),
                &e.key(),
            ) {
                e.prevent_default();
            }
        });
    let kd_js = keydown.into_js_value();
    let _ = canvas.add_event_listener_with_callback("keydown", kd_js.unchecked_ref());
    keep.push(kd_js);

    // Browser back (ADR 0061): one history entry acts as a trap; `popstate` asks the shell
    // to go back, which re-arms the trap while there is somewhere to go inside the app.
    if let Some(window) = web_sys::window() {
        history_trap();
        let back_proxy = proxy.clone();
        let on_pop = Closure::<dyn FnMut(web_sys::Event)>::new(move |_e: web_sys::Event| {
            let _ = back_proxy.send_event(WebEvent::HistoryBack);
        });
        let pop_js = on_pop.into_js_value();
        let _ = window.add_event_listener_with_callback("popstate", pop_js.unchecked_ref());
        keep.push(pop_js);
    }

    // Native DOM `paste` listener on `window`: works over HTTP and HTTPS and inside the HA
    // ingress iframe without clipboard-read permission prompts.
    if let Some(window) = web_sys::window() {
        let on_paste = Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(
            move |e: web_sys::ClipboardEvent| {
                last_dom_paste_ms.set(perf_now());
                let raw = e
                    .clipboard_data()
                    .and_then(|d| d.get_data("text/plain").ok())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| local_clipboard.borrow().clone());
                let text = raw.replace("\r\n", "\n");
                if !text.is_empty() {
                    e.prevent_default();
                    pending.borrow_mut().push(egui::Event::Paste(text));
                    let _ = proxy.send_event(WebEvent::ClipboardPaste);
                }
            },
        );
        let p_js = on_paste.into_js_value();
        let _ = window.add_event_listener_with_callback("paste", p_js.unchecked_ref());
        keep.push(p_js);
    }
    keep
}

/// Pushes the one history entry that catches the browser's back (ADR 0061).
fn history_trap() {
    if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = h.push_state(&JsValue::from_str("floorlight"), "");
    }
}

/// Reads plain text from `navigator.clipboard.readText()` when available (Safari fallback
/// when the browser does not emit a DOM `paste` event for a focused `<canvas>`, F13).
async fn read_browser_clipboard() -> Option<String> {
    let window = web_sys::window()?;
    let nav = window.navigator();
    let val = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")).ok()?;
    let cb = val.dyn_into::<web_sys::Clipboard>().ok()?;
    let text = wasm_bindgen_futures::JsFuture::from(cb.read_text())
        .await
        .ok()?;
    text.as_string()
}

/// Copies `text` to the browser clipboard: `navigator.clipboard.writeText` first, falling
/// back to a hidden `<textarea>` + `document.execCommand("copy")` on HTTP / strict iframes
/// while restoring focus to the canvas (F13).
fn write_browser_clipboard(canvas: &HtmlCanvasElement, text: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let nav = window.navigator();
    if let Ok(val) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard"))
        && let Ok(cb) = val.dyn_into::<web_sys::Clipboard>()
    {
        let promise = cb.write_text(text);
        let canvas = canvas.clone();
        let fallback = text.to_owned();
        wasm_bindgen_futures::spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(promise).await.is_err() {
                exec_command_copy(&canvas, &fallback);
            }
        });
        return;
    }
    exec_command_copy(canvas, text);
}

fn exec_command_copy(canvas: &HtmlCanvasElement, text: &str) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(body) = doc.body() else {
        return;
    };
    let Ok(el) = doc.create_element("textarea") else {
        return;
    };
    let Ok(area) = el.dyn_into::<web_sys::HtmlTextAreaElement>() else {
        return;
    };
    area.set_value(text);
    let _ = area.set_attribute("style", "position:fixed;top:-9999px;left:-9999px;opacity:0");
    if body.append_child(&area).is_err() {
        return;
    }
    let _ = area.focus();
    area.select();
    if let Ok(exec) = js_sys::Reflect::get(&doc, &JsValue::from_str("execCommand"))
        && let Ok(func) = exec.dyn_into::<js_sys::Function>()
    {
        let _ = func.call1(&doc, &JsValue::from_str("copy"));
    }
    let _ = body.remove_child(&area);
    let _ = canvas.focus();
}
