//! Server dashboard page (P4.4.3): top "3D | Dashboard" tab bar, per-server tabs and
//! one-finger horizontal swipe, responsive tile grid with thresholds and 24 h sparklines,
//! tap-to-open detail chart with min/max band, and admin setup.

pub mod chart;
pub mod metrics;
pub mod setup;
pub mod tiles;
pub mod view;

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash};
use glam::Vec2;

use self::chart::SparkCache;
use self::tiles::{TileLevel, format_tile_value, tile_label, tile_level};
use crate::I18n;
use crate::gesture::{SwipeDir, horizontal_swipe};

pub use crate::app::page::Page;

/// State of the viewer's dashboard page.
#[derive(Default)]
pub struct DashboardPage {
    pub page: Page,
    pub selected: usize,
    /// Index of the tile whose larger 24 h chart window is open.
    pub open_tile: Option<usize>,
    pub spark: SparkCache,
    /// `dashboards_rev` for which `GetHistory` was already sent in this session.
    history_requested_rev: Option<u32>,
    /// Reusable text scratch for tile values.
    val_buf: String,
    /// Pointer press origin inside the dashboard for horizontal swipe detection.
    swipe_start: Option<Vec2>,
    /// 24 h series for the charts and sparklines (P8.6.2).
    pub series: view::SeriesCache,
    /// The "Thresholds" button was pressed (the shell opens the setup).
    pub setup_request: bool,
}

impl DashboardPage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.page == Page::Dashboard
    }

    /// Switches between the 3D scene and the dashboard page. Returns `true` if changed.
    pub fn switch_page(&mut self, page: Page) -> bool {
        if self.page == page {
            return false;
        }
        self.page = page;
        self.open_tile = None;
        self.swipe_start = None;
        true
    }

    /// Opens the dashboard page on the server with `server_id` (P4.4.4).
    pub fn open_server(&mut self, server_id: &str, dashboards: Option<&Dashboards>) -> bool {
        let mut changed = self.switch_page(Page::Dashboard);
        if let Some(d) = dashboards
            && let Some(i) = d.servers.iter().position(|s| &*s.id == server_id)
            && self.selected != i
        {
            self.selected = i;
            self.open_tile = None;
            changed = true;
        }
        changed
    }

    /// Moves to the next (`SwipeDir::Left`) or previous (`SwipeDir::Right`) server.
    pub fn swipe(&mut self, dir: SwipeDir, server_count: usize) -> bool {
        if server_count <= 1 {
            return false;
        }
        let max = server_count - 1;
        let cur = self.selected.min(max);
        let next = match dir {
            SwipeDir::Left => (cur + 1).min(max),
            SwipeDir::Right => cur.saturating_sub(1),
        };
        if next != cur {
            self.selected = next;
            self.open_tile = None;
            true
        } else {
            false
        }
    }

    /// The currently selected server, clamping the index to the list.
    pub fn current_server<'a>(&self, dashboards: Option<&'a Dashboards>) -> Option<&'a ServerDash> {
        let servers = &dashboards?.servers;
        if servers.is_empty() {
            return None;
        }
        Some(&servers[self.selected.min(servers.len() - 1)])
    }

    /// Returns the tile entities to request via `ClientMsg::GetHistory` once when the
    /// dashboard page is open and connected (or after dashboards changed / reconnected).
    pub fn take_history_request(
        &mut self,
        dashboards: Option<&Dashboards>,
        dashboards_rev: u32,
        connected: bool,
    ) -> Option<Vec<EntityRef>> {
        if !connected {
            self.history_requested_rev = None;
            return None;
        }
        if self.page != Page::Dashboard {
            return None;
        }
        if self.history_requested_rev == Some(dashboards_rev) {
            return None;
        }
        let entities = dashboards?.entities();
        self.history_requested_rev = Some(dashboards_rev);
        (!entities.is_empty()).then_some(entities)
    }

    /// Forgets the last `GetHistory` (e.g. on reconnect) so the page asks once again.
    pub fn forget_history_request(&mut self) {
        self.history_requested_rev = None;
    }

    /// Draws the floating "3D | Dashboard" tab pill in viewer mode, at the top centre of
    /// the whole screen. Returns `true` if the page changed.
    pub fn show_tab_bar(&mut self, ctx: &egui::Context, i18n: &I18n) -> bool {
        let mut chrome = crate::chrome::Chrome::default();
        chrome.begin(ctx.content_rect());
        self.show_tab_bar_in(ctx, &mut chrome, i18n)
    }

    /// Like [`DashboardPage::show_tab_bar`], as the first element of the chrome's top
    /// centre slot, so the trigger bar (P7.1.4) stacks below it instead of under it.
    pub fn show_tab_bar_in(
        &mut self,
        ctx: &egui::Context,
        chrome: &mut crate::chrome::Chrome,
        i18n: &I18n,
    ) -> bool {
        let mut changed = false;
        chrome.show_with(
            ctx,
            crate::chrome::Slot::TopCenter,
            "viewer-page-tabs",
            |a| a.order(egui::Order::Foreground),
            |area| {
                egui::Frame::popup(area.style())
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(area, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(self.page == Page::Scene3d, i18n.t("tab-3d"))
                                .clicked()
                            {
                                changed |= self.switch_page(Page::Scene3d);
                            }
                            if ui
                                .selectable_label(
                                    self.page == Page::Dashboard,
                                    i18n.t("tab-dashboard"),
                                )
                                .clicked()
                            {
                                changed |= self.switch_page(Page::Dashboard);
                            }
                        });
                    });
            },
        );
        changed
    }

    /// Draws the full dashboard page (server tabs, tile grid, sparklines, detail chart
    /// modal, horizontal swipe). Returns `true` if navigation/state changed.
    pub fn show_page(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        replica: &Replica,
        now_unix_s: Option<i64>,
        admin: bool,
    ) -> bool {
        let mut changed = false;
        let dashboards = replica.dashboards();
        let server_count = dashboards.map_or(0, |d| d.servers.len());
        if server_count > 0 {
            self.selected = self.selected.min(server_count - 1);
        } else {
            self.selected = 0;
            self.open_tile = None;
        }

        let ctx = root.ctx().clone();
        // detect one-finger horizontal swipe on the dashboard surface (when no modal chart)
        if self.open_tile.is_none() && server_count > 1 {
            let (pressed, released) = ctx.input(|i| {
                let p = i
                    .pointer
                    .primary_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten();
                let r = i
                    .pointer
                    .primary_released()
                    .then(|| i.pointer.interact_pos())
                    .flatten();
                (p, r)
            });
            if let Some(p) = pressed {
                self.swipe_start = Some(Vec2::new(p.x, p.y));
            }
            if let Some(end) = released
                && let Some(start) = self.swipe_start.take()
                && let Some(dir) = horizontal_swipe(start, Vec2::new(end.x, end.y))
            {
                changed |= self.swipe(dir, server_count);
            }
        }

        let tk = crate::ds::tokens(root.ctx());
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tk.bg).inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: tk.space[4] as i8,
                bottom: 0,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("dashboard-page-body")),
                    |ui| {
                        let Some(dash) = dashboards.filter(|d| !d.servers.is_empty()) else {
                            crate::ds::surfaces::EmptyState::new(
                                crate::ds::icon::Icon::Server,
                                i18n.t("dash-empty").as_ref(),
                                "",
                            )
                            .show(ui);
                            return;
                        };
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // a centred column, at most the page width (design system v2)
                                let out = crate::ds::layout::page_column(ui, tk.width.page, |ui| {
                                    let out = view::body(
                                        ui,
                                        &dash.servers,
                                        self.selected,
                                        replica,
                                        i18n,
                                        now_unix_s,
                                        admin,
                                        &mut self.series,
                                    );
                                    ui.add_space(tk.space[5]);
                                    out
                                });
                                if let Some(i) = out.select
                                    && i != self.selected
                                {
                                    self.selected = i;
                                    self.open_tile = None;
                                    changed = true;
                                }
                                if let Some(i) = out.open_tile {
                                    self.open_tile = Some(i);
                                    changed = true;
                                }
                                if out.thresholds {
                                    self.setup_request = true;
                                    changed = true;
                                }
                            });
                        let srv = &dash.servers[self.selected.min(dash.servers.len() - 1)];
                        if let Some(ti) = self.open_tile {
                            match srv.tiles.get(ti) {
                                Some(tile) => {
                                    if !self.detail(&ctx, srv, tile, replica, i18n, now_unix_s) {
                                        self.open_tile = None;
                                        changed = true;
                                    }
                                }
                                None => self.open_tile = None,
                            }
                        }
                    },
                );
            });
        changed
    }

    /// The 24 h chart of one tile over a dimmed page; `false` once it was closed.
    fn detail(
        &mut self,
        ctx: &egui::Context,
        srv: &ServerDash,
        tile: &floorlight_protocol::dash::Tile,
        replica: &Replica,
        i18n: &I18n,
        now_unix_s: Option<i64>,
    ) -> bool {
        use crate::ds::text;
        let t = crate::ds::tokens(ctx);
        let screen = ctx.content_rect();
        let w = 640.0_f32.min(screen.width() - 32.0);
        let h = 380.0_f32.min(screen.height() - 32.0);
        let rect = egui::Rect::from_center_size(screen.center(), egui::vec2(w, h));
        let mut open = !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(egui::Id::unique("dash-detail"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .show(ctx, |ui| {
                let scrim = ui.interact(
                    screen,
                    egui::Id::unique("dash-detail-scrim"),
                    egui::Sense::click(),
                );
                ui.painter()
                    .rect_filled(screen, 0.0, t.shade.gamma_multiply(0.6));
                crate::ds::surfaces::paint_glass(ui, rect, t.radius.panel, true);
                ui.interact(
                    rect,
                    egui::Id::unique("dash-detail-card"),
                    egui::Sense::click(),
                );
                if scrim.clicked()
                    && ctx
                        .input(|i| i.pointer.interact_pos())
                        .is_some_and(|p| !rect.contains(p))
                {
                    open = false;
                }
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(20.0)));
                let level = tile_level(tile, replica);
                ui.horizontal(|ui| {
                    ui.label(text::title(
                        format!("{} · {}", srv.name, tile_label(tile, i18n)),
                        &t,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::X)
                            .tooltip(&i18n.t("panel-close"))
                            .show(ui)
                            .clicked()
                        {
                            open = false;
                        }
                    });
                });
                format_tile_value(&mut self.val_buf, tile, replica, i18n.lang(), now_unix_s);
                let (n, unit) = crate::info_card::split_unit(&self.val_buf);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(text::display(n, &t, false));
                    ui.label(text::small(unit, &t).color(t.dim));
                });
                ui.add_space(8.0);
                if tile.metric == Metric::Services {
                    for row in view::service_rows(tile, replica) {
                        ui.label(text::mono(format!("{} · {:?}", row.name, row.status), &t));
                    }
                } else if let Some(e) = tile.entities.first() {
                    match self.series.get(e, replica.history()) {
                        Some(s) => {
                            let color = match level {
                                TileLevel::Normal => t.text,
                                TileLevel::Warn => t.warn,
                                TileLevel::Crit => t.alert,
                            };
                            let labels: [&str; 5] = ["−24 h", "−18 h", "−12 h", "−6 h", "0"];
                            crate::ds::data::AreaChart::new(("dash-detail", e.id.as_str()), s)
                                .band(true)
                                .dots(true)
                                .threshold(tile.warn)
                                .color(color)
                                .x_labels(&labels)
                                .height(ui.available_height().max(120.0))
                                .show(&mut ui);
                        }
                        None => {
                            ui.label(
                                text::small(i18n.t("dash-no-history").as_ref(), &t).color(t.dim),
                            );
                        }
                    }
                }
            });
        open
    }
}
