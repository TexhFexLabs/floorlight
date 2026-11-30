//! Server dashboard page (P4.4.3): top "3D | Dashboard" tab bar, per-server tabs and
//! one-finger horizontal swipe, responsive tile grid with thresholds and 24 h sparklines,
//! tap-to-open detail chart with min/max band, and admin setup.

pub mod chart;
pub mod metrics;
pub mod setup;
pub mod tiles;

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash};
use glam::Vec2;

use self::chart::{SparkCache, draw_detail_chart};
use self::tiles::{
    MIN_TILE_H, MIN_TILE_W, TILE_GAP, TileLevel, format_tile_value, grid_columns, tile_label,
    tile_level,
};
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

        let tk = crate::style::tokens(root.ctx());
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tk.bg).inner_margin(egui::Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 16,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("dashboard-page-body")),
                    |ui| {
                        let Some(dash) = dashboards.filter(|d| !d.servers.is_empty()) else {
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    egui::RichText::new(i18n.t("dash-empty"))
                                        .size(16.0)
                                        .color(tk.dim),
                                );
                            });
                            return;
                        };

                        // Server tab strip
                        ui.horizontal_wrapped(|ui| {
                            for (i, srv) in dash.servers.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        self.selected == i,
                                        egui::RichText::new(&*srv.name).size(15.0),
                                    )
                                    .clicked()
                                    && self.selected != i
                                {
                                    self.selected = i;
                                    self.open_tile = None;
                                    changed = true;
                                }
                            }
                        });
                        ui.add_space(10.0);

                        let srv = &dash.servers[self.selected];
                        if srv.tiles.is_empty() {
                            ui.weak(i18n.t("dash-no-tiles"));
                            return;
                        }

                        // Responsive tile grid: min 180 × 120 px, 2 columns at 800 px
                        let avail_w = ui.available_width().max(MIN_TILE_W);
                        let cols = grid_columns(avail_w);
                        let tile_w = ((avail_w - TILE_GAP * (cols.saturating_sub(1) as f32))
                            / cols as f32)
                            .max(MIN_TILE_W);
                        let tile_h = MIN_TILE_H.max(132.0);
                        let lang = i18n.lang();

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for (row_idx, row) in srv.tiles.chunks(cols).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = TILE_GAP;
                                    for (col_idx, tile) in row.iter().enumerate() {
                                        let tile_idx = row_idx * cols + col_idx;
                                        let level = tile_level(tile, replica);
                                        format_tile_value(
                                            &mut self.val_buf,
                                            tile,
                                            replica,
                                            lang,
                                            now_unix_s,
                                        );
                                        let label = tile_label(tile, i18n);
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(tile_w, tile_h),
                                            egui::Sense::click(),
                                        );
                                        let painter = ui.painter_at(rect);
                                        let stroke_w =
                                            if level == TileLevel::Normal { 1.0 } else { 2.0 };
                                        painter.rect(
                                            rect,
                                            8.0,
                                            level.fill(&tk),
                                            egui::Stroke::new(stroke_w, level.color(&tk)),
                                            egui::StrokeKind::Inside,
                                        );
                                        // Label (top-left)
                                        painter.text(
                                            egui::pos2(rect.left() + 12.0, rect.top() + 10.0),
                                            egui::Align2::LEFT_TOP,
                                            label.as_ref(),
                                            egui::FontId::proportional(13.0),
                                            tk.dim,
                                        );
                                        // Current value (prominent)
                                        let val_col = match level {
                                            TileLevel::Normal => tk.text,
                                            TileLevel::Warn | TileLevel::Crit => level.color(&tk),
                                        };
                                        painter.text(
                                            egui::pos2(rect.left() + 12.0, rect.top() + 30.0),
                                            egui::Align2::LEFT_TOP,
                                            &self.val_buf,
                                            egui::FontId::proportional(24.0),
                                            val_col,
                                        );
                                        // 24 h sparkline (bottom band) for numeric metrics
                                        if tile.metric != Metric::Services
                                            && tile.metric != Metric::Uptime
                                            && let Some(entity) = tile.entities.first()
                                        {
                                            let spark_rect = egui::Rect::from_min_max(
                                                egui::pos2(rect.left() + 10.0, rect.top() + 68.0),
                                                egui::pos2(
                                                    rect.right() - 10.0,
                                                    rect.bottom() - 10.0,
                                                ),
                                            );
                                            self.spark.draw(
                                                &painter,
                                                spark_rect,
                                                entity,
                                                replica.history(),
                                                egui::Stroke::new(1.5, level.color(&tk)),
                                            );
                                        }
                                        if resp.clicked() {
                                            self.open_tile = Some(tile_idx);
                                            changed = true;
                                        }
                                    }
                                });
                                ui.add_space(TILE_GAP);
                            }
                        });

                        // Detail chart window for a tapped tile
                        if let Some(ti) = self.open_tile {
                            if let Some(tile) = srv.tiles.get(ti) {
                                let mut stay_open = true;
                                let title = format!("{} – {}", srv.name, tile_label(tile, i18n));
                                let level = tile_level(tile, replica);
                                egui::Window::new(title)
                                    .open(&mut stay_open)
                                    .collapsible(false)
                                    .resizable(true)
                                    .default_width(560.0)
                                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                                    .show(&ctx, |ui| {
                                        format_tile_value(
                                            &mut self.val_buf,
                                            tile,
                                            replica,
                                            lang,
                                            now_unix_s,
                                        );
                                        ui.horizontal(|ui| {
                                            ui.strong(
                                                egui::RichText::new(&self.val_buf).size(22.0),
                                            );
                                            if let Some(w) = tile.warn {
                                                let mut a = crate::FluentArgs::new();
                                                a.set("v", w.to_string());
                                                ui.weak(
                                                    i18n.t_args("dash-threshold-warn", Some(&a)),
                                                );
                                            }
                                            if let Some(c) = tile.crit {
                                                let mut a = crate::FluentArgs::new();
                                                a.set("v", c.to_string());
                                                ui.weak(
                                                    i18n.t_args("dash-threshold-crit", Some(&a)),
                                                );
                                            }
                                        });
                                        ui.add_space(6.0);
                                        if tile.metric == Metric::Services {
                                            for e in &tile.entities {
                                                let st = replica
                                                    .view(e)
                                                    .map_or("–", |v| v.state.as_ref());
                                                ui.label(format!("{}: {st}", e.id.as_str()));
                                            }
                                        } else if let Some(entity) = tile.entities.first() {
                                            let empty = i18n.t("dash-no-history");
                                            draw_detail_chart(
                                                ui,
                                                entity,
                                                replica.history(),
                                                tile.warn,
                                                tile.crit,
                                                level.color(&tk),
                                                lang,
                                                empty.as_ref(),
                                            );
                                        }
                                    });
                                if !stay_open {
                                    self.open_tile = None;
                                    changed = true;
                                }
                            } else {
                                self.open_tile = None;
                            }
                        }
                    },
                );
            });
        changed
    }
}
