//! The I/O thread: a tokio `current_thread` runtime that owns the Home Assistant socket
//! and the [`Core`], and talks to the UI replica through the in-process transport.
//!
//! The UI never blocks on it: UI → I/O uses `try_send` plus an [`IoWake`]; I/O → UI uses
//! the client waker of the in-process pair (an `EventLoopProxy` in the shell).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use floorlight_core::{Core, HaEvents, SendError, ServerEnd, Waker};
use floorlight_ha::tokio_transport::{self, HaSocket, Received, TlsConfig, TransportError};
use floorlight_ha::{HaClient, HaClientConfig, Input, Outputs, Token};
use floorlight_protocol::{ServerMsg, SourceId};
use tokio::sync::Notify;

/// The interval of the HA client's clock tick (pings, missed-pong detection).
const TICK: Duration = Duration::from_secs(1);

/// What the I/O thread connects to.
#[derive(Debug, Clone)]
pub struct IoConfig {
    /// `ws://…/api/websocket` or `wss://…/api/websocket`.
    pub ha_url: String,
    pub token: Token,
    /// Extra PEM CA certificates trusted for `wss://` (on top of the platform roots).
    pub ca_file: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("cannot read the CA file {}: {msg}", path.display())]
    CaFile { path: PathBuf, msg: String },
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("cannot start the I/O runtime: {0}")]
    Runtime(String),
}

/// Wakes the I/O runtime: on a UI message (the server-side [`Waker`] of the in-process
/// pair) and on shutdown.
#[derive(Debug, Default)]
pub struct IoWake {
    notify: Notify,
    stop: AtomicBool,
    stop_notify: Notify,
}

impl IoWake {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        self.notify.notify_one();
    }
}

impl Waker for IoWake {
    fn wake(&self) {
        self.notify.notify_one();
    }
}

/// A running I/O thread. Dropping it stops and joins the thread.
pub struct IoThread {
    handle: Option<JoinHandle<()>>,
    wake: Arc<IoWake>,
}

impl IoThread {
    /// Starts the thread. `wake` must be the server-side waker `server` was created with.
    pub fn spawn(cfg: IoConfig, server: ServerEnd, wake: Arc<IoWake>) -> Result<Self, IoError> {
        let ca = match &cfg.ca_file {
            None => None,
            Some(path) => Some(std::fs::read(path).map_err(|e| IoError::CaFile {
                path: path.clone(),
                msg: e.to_string(),
            })?),
        };
        let tls = tokio_transport::tls_config(ca.as_deref())?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|e| IoError::Runtime(e.to_string()))?;
        let w = wake.clone();
        let handle = std::thread::Builder::new()
            .name("floorlight-io".into())
            .spawn(move || {
                rt.block_on(Io::new(cfg, tls, server, w).run());
            })
            .map_err(|e| IoError::Runtime(e.to_string()))?;
        Ok(Self {
            handle: Some(handle),
            wake,
        })
    }

    /// Stops the runtime and waits for the thread.
    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    fn stop_and_join(&mut self) {
        self.wake.request_stop();
        if let Some(h) = self.handle.take()
            && h.join().is_err()
        {
            tracing::error!("the I/O thread panicked");
        }
    }
}

impl Drop for IoThread {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

struct Io {
    url: String,
    tls: TlsConfig,
    server: ServerEnd,
    wake: Arc<IoWake>,
    start: Instant,
    ha: HaClient,
    core: Core,
    out: Outputs,
    msgs: Vec<ServerMsg>,
    socket: Option<HaSocket>,
    open_at_ms: Option<u64>,
    /// The UI end is gone; nothing left to serve.
    ui_gone: bool,
}

impl Io {
    fn new(cfg: IoConfig, tls: TlsConfig, server: ServerEnd, wake: Arc<IoWake>) -> Self {
        let jitter_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            url: cfg.ha_url,
            tls,
            server,
            wake,
            start: Instant::now(),
            ha: HaClient::new(HaClientConfig {
                token: cfg.token,
                source: SourceId(0),
                jitter_seed,
            }),
            core: Core::new(),
            out: Outputs::default(),
            msgs: Vec::new(),
            socket: None,
            open_at_ms: None,
            ui_gone: false,
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    async fn run(mut self) {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let now = self.now_ms();
        self.ha.start(now, &mut self.out);
        loop {
            self.flush().await;
            if self.wake.stopping() || self.ui_gone {
                break;
            }
            let reconnect_due = (self.socket.is_none())
                .then_some(self.open_at_ms)
                .flatten()
                .map(|ms| tokio::time::Instant::from_std(self.start + Duration::from_millis(ms)));
            tokio::select! {
                r = recv_opt(&mut self.socket) => {
                    let now_ms = self.now_ms();
                    match r {
                        Received::Text(text) => {
                            self.ha.handle(Input::Text { text: &text, now_ms }, &mut self.out);
                        }
                        Received::Closed => {
                            self.socket = None;
                            self.ha.handle(Input::Closed { now_ms }, &mut self.out);
                        }
                    }
                }
                () = self.wake.notify.notified() => self.drain_ui(),
                _ = tick.tick() => {
                    let now_ms = self.now_ms();
                    self.ha.handle(Input::Tick { now_ms }, &mut self.out);
                }
                () = sleep_until_opt(reconnect_due) => {
                    self.open_at_ms = None;
                    if !self.open_socket().await {
                        break;
                    }
                }
            }
        }
        if let Some(s) = self.socket.take() {
            tokio_transport::close(s).await;
        }
    }

    /// Connects; returns `false` when a stop request interrupted it.
    async fn open_socket(&mut self) -> bool {
        let result = tokio::select! {
            r = tokio_transport::connect(&self.url, &self.tls) => r,
            () = self.wake.stop_notify.notified() => return false,
        };
        let now_ms = self.now_ms();
        match result {
            Ok(socket) => {
                self.socket = Some(socket);
                self.ha.handle(Input::Opened { now_ms }, &mut self.out);
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot reach Home Assistant");
                self.ha.handle(Input::Closed { now_ms }, &mut self.out);
            }
        }
        true
    }

    fn drain_ui(&mut self) {
        while let Some(msg) = self.server.try_recv() {
            if let Some((id, cmd)) = self.core.on_client(msg, &mut self.msgs) {
                let now_ms = self.now_ms();
                self.ha.handle(
                    Input::Command {
                        id,
                        cmd: &cmd,
                        now_ms,
                    },
                    &mut self.out,
                );
            }
        }
    }

    /// Acts on the HA client's outputs until none are left: frames to send, messages for
    /// the UI, socket open and close requests.
    async fn flush(&mut self) {
        loop {
            if let Some(state) = self.out.state {
                tracing::info!(?state, "Home Assistant connection");
            }
            self.core.on_ha(
                HaEvents {
                    diffs: &self.out.diffs,
                    snapshot_complete: self.out.snapshot_complete,
                    results: &self.out.results,
                    state: self.out.state,
                },
                &mut self.msgs,
            );
            if let Some(at) = self.out.open_socket_at_ms {
                self.open_at_ms = Some(at);
            }
            let mut close = self.out.close_socket;
            let sends = std::mem::take(&mut self.out.send);
            self.out.clear();

            if let Some(socket) = self.socket.as_mut() {
                for text in sends {
                    if let Err(e) = tokio_transport::send(socket, text).await {
                        tracing::debug!(error = %e, "send to Home Assistant failed");
                        close = true;
                        break;
                    }
                }
            }
            for msg in self.msgs.drain(..) {
                match self.server.send(msg) {
                    Ok(()) => {}
                    Err(SendError::Full) => {
                        tracing::error!("UI queue full; a server message was dropped");
                    }
                    Err(SendError::Closed) => self.ui_gone = true,
                }
            }
            match self.socket.take() {
                Some(socket) if close => {
                    tokio_transport::close(socket).await;
                    let now_ms = self.now_ms();
                    self.ha.handle(Input::Closed { now_ms }, &mut self.out);
                }
                other => {
                    self.socket = other;
                    break;
                }
            }
        }
    }
}

async fn recv_opt(socket: &mut Option<HaSocket>) -> Received {
    match socket {
        Some(s) => tokio_transport::recv(s).await,
        None => std::future::pending().await,
    }
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}
