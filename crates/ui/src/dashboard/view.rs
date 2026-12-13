//! The dashboard page in the design's layout (P8.6.2, design spec §5.3): a header with
//! the server's name, the live line and the server tabs, a KPI row, the CPU 24 h chart,
//! storage per mount, the services table, network charts and a footer.
//!
//! Pure helpers ([`service_rows`], [`kpi_tiles`]) are tested; the drawing reads the
//! replica only.

use floorlight_core::Replica;
use floorlight_core::history::HistoryStore;
use floorlight_protocol::dash::{Metric, ServerDash, Tile};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};

use super::tiles::{TileLevel, format_tile_value, tile_label, tile_level};
use crate::I18n;
use crate::ds::icon::Icon;
use crate::ds::text;

/// A service's state, in the table's sort order (problems first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServiceStatus {
    Down,
    Unknown,
    Up,
}

/// One row of the services table.
#[derive(Clone, Debug)]
pub struct ServiceRow {
    pub entity: EntityRef,
    pub name: String,
    pub status: ServiceStatus,
    pub cpu: Option<f64>,
    pub mem_bytes: Option<f64>,
    pub uptime: Option<String>,
}

fn num_attr(s: &EntityState, k: &str) -> Option<f64> {
    match attr(&s.attributes, k) {
        Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

fn str_attr<'a>(s: &'a EntityState, k: &str) -> Option<&'a str> {
    match attr(&s.attributes, k) {
        Some(AttrValue::Str(v)) if !v.is_empty() => Some(v),
        _ => None,
    }
}

/// The rows of a `Services` tile, problems first, then by name.
pub fn service_rows(tile: &Tile, replica: &Replica) -> Vec<ServiceRow> {
    let mut rows: Vec<ServiceRow> = tile
        .entities
        .iter()
        .map(|e| {
            let s = replica.view(e);
            let status = match s.and_then(|s| floorlight_core::alerts::service_up(&s.state)) {
                Some(true) => ServiceStatus::Up,
                Some(false) => ServiceStatus::Down,
                None => ServiceStatus::Unknown,
            };
            ServiceRow {
                entity: e.clone(),
                name: s.map_or_else(
                    || e.id.as_str().to_owned(),
                    |s| crate::panel::display_name(e, s).to_owned(),
                ),
                status,
                cpu: s.and_then(|s| num_attr(s, "cpu_percent")),
                mem_bytes: s.and_then(|s| num_attr(s, "memory_bytes")),
                uptime: s.and_then(|s| str_attr(s, "uptime")).map(str::to_owned),
            }
        })
        .collect();
    rows.sort_by(|a, b| a.status.cmp(&b.status).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// Whether a tile's first entity has a usable state.
pub fn has_data(tile: &Tile, replica: &Replica) -> bool {
    tile.entities.iter().any(|e| {
        replica
            .view(e)
            .is_some_and(|s| !matches!(&*s.state, "" | "unavailable" | "unknown"))
    })
}

/// The KPI row: the first tile with data of CPU, RAM, temperature, load and uptime.
pub fn kpi_tiles<'a>(srv: &'a ServerDash, replica: &Replica) -> Vec<&'a Tile> {
    [
        Metric::CpuPercent,
        Metric::RamPercent,
        Metric::Temperature,
        Metric::Load,
        Metric::Uptime,
    ]
    .iter()
    .filter_map(|m| {
        srv.tiles
            .iter()
            .find(|t| t.metric == *m && has_data(t, replica))
    })
    .collect()
}

/// One entity's 24 h history as mean, min and max, cached per history revision.
#[derive(Default)]
pub struct SeriesCache {
    entries: Vec<Cached>,
}

struct Cached {
    entity: EntityRef,
    rev: u32,
    mean: Vec<f32>,
    min: Vec<f32>,
    max: Vec<f32>,
}

impl SeriesCache {
    /// The series of `e`, rebuilt only when its history changed.
    pub fn get(&mut self, e: &EntityRef, h: &HistoryStore) -> Option<crate::ds::data::Series<'_>> {
        let sid = h.series(e)?;
        let rev = h.revision(sid);
        let i = match self.entries.iter().position(|c| c.entity == *e) {
            Some(i) => i,
            None => {
                self.entries.push(Cached {
                    entity: e.clone(),
                    rev: u32::MAX,
                    mean: Vec::new(),
                    min: Vec::new(),
                    max: Vec::new(),
                });
                self.entries.len() - 1
            }
        };
        let c = &mut self.entries[i];
        if c.rev != rev {
            c.rev = rev;
            c.mean.clear();
            c.min.clear();
            c.max.clear();
            let (_, it) = h.buckets(sid);
            for b in it {
                c.mean.push(b.avg);
                c.min.push(b.min);
                c.max.push(b.max);
            }
        }
        (c.mean.iter().any(|v| v.is_finite())).then(|| crate::ds::data::Series {
            mean: &c.mean,
            min: &c.min,
            max: &c.max,
            rev: u64::from(rev) | ((i as u64) << 32),
        })
    }

    /// The last `n` finite means of `e` (sparklines).
    pub fn recent(&mut self, e: &EntityRef, h: &HistoryStore, n: usize) -> Vec<f32> {
        self.get(e, h).map_or_else(Vec::new, |s| {
            let v: Vec<f32> = s.mean.iter().copied().filter(|v| v.is_finite()).collect();
            let from = v.len().saturating_sub(n);
            v[from..].to_vec()
        })
    }
}

fn metric_icon(m: Metric) -> Icon {
    match m {
        Metric::CpuPercent => Icon::Cpu,
        Metric::RamPercent => Icon::MemoryStick,
        Metric::Temperature => Icon::Thermometer,
        Metric::Load => Icon::Activity,
        Metric::Uptime => Icon::Clock,
        Metric::Disk => Icon::HardDrive,
        Metric::NetRx | Metric::NetTx => Icon::Network,
        Metric::Services => Icon::Server,
        Metric::Generic => Icon::Activity,
    }
}

fn level_color(level: TileLevel, t: &crate::ds::Tokens) -> Option<egui::Color32> {
    match level {
        TileLevel::Normal => None,
        TileLevel::Warn => Some(t.warn),
        TileLevel::Crit => Some(t.alert),
    }
}

/// "9.8 / 16 GB" from byte attributes.
fn gb_pair(used: f64, total: f64, lang: &str) -> String {
    let (div, unit) = if total >= 1e12 {
        (1e12, "TB")
    } else if total >= 1e9 {
        (1e9, "GB")
    } else {
        (1e6, "MB")
    };
    let f = |v: f64| {
        let s = if v / div >= 10.0 {
            format!("{:.0}", v / div)
        } else {
            format!("{:.1}", v / div)
        };
        if lang == "de" { s.replace('.', ",") } else { s }
    };
    format!("{} / {} {unit}", f(used), f(total))
}

/// What the page did this frame.
#[derive(Default)]
pub struct ViewOut {
    pub select: Option<usize>,
    pub open_tile: Option<usize>,
    pub thresholds: bool,
}

/// A card with a title row (left title, right note) around `add`.
fn card(
    ui: &mut egui::Ui,
    title: &str,
    note: Option<&str>,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let t = crate::ds::tokens(ui.ctx());
    egui::Frame::new()
        .fill(t.card)
        .stroke(egui::Stroke::new(1.0, t.line))
        .corner_radius(t.radius.large)
        .inner_margin(egui::Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(text::body(title, &t));
                if let Some(n) = note {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(text::small(n, &t).color(t.dim));
                    });
                }
            });
            ui.add_space(t.space[1]);
            add(ui);
        })
        .response
}

/// The page body for `srv` (the caller draws the panel and handles the outputs).
#[allow(clippy::too_many_arguments)]
pub fn body(
    ui: &mut egui::Ui,
    servers: &[ServerDash],
    selected: usize,
    replica: &Replica,
    i18n: &I18n,
    now_unix_s: Option<i64>,
    admin: bool,
    series: &mut SeriesCache,
) -> ViewOut {
    let mut out = ViewOut::default();
    let t = crate::ds::tokens(ui.ctx());
    let lang = i18n.lang();
    let srv = &servers[selected];
    let history = replica.history();
    let wide = ui.available_width() >= 900.0;

    // --- header: eyebrow, name, live line | server tabs, thresholds
    let mut args = crate::FluentArgs::new();
    args.set("n", servers.len() as i64);
    let eyebrow = i18n.t_args("dash-eyebrow", Some(&args)).into_owned();
    let header = |ui: &mut egui::Ui, out: &mut ViewOut| {
        ui.vertical(|ui| {
            ui.label(text::eyebrow(&eyebrow, &t));
            ui.add_space(t.space[0]);
            ui.label(text::display(&*srv.name, &t, true));
            ui.add_space(t.space[0]);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                crate::ds::surfaces::StatusDot::new(t.text)
                    .size(5.0)
                    .show(ui);
                ui.label(text::small(i18n.t("dash-live").as_ref(), &t));
                if let Some(kind) = system_line(srv, replica) {
                    ui.add_space(t.space[1]);
                    ui.label(text::small(kind, &t).color(t.dim));
                }
                let warn: Vec<&Tile> = srv
                    .tiles
                    .iter()
                    .filter(|x| tile_level(x, replica) != TileLevel::Normal)
                    .collect();
                if let Some(first) = warn.first() {
                    ui.add_space(t.space[1]);
                    let worst = warn
                        .iter()
                        .map(|x| tile_level(x, replica))
                        .max()
                        .unwrap_or(TileLevel::Warn);
                    let c = level_color(worst, &t).unwrap_or(t.warn);
                    crate::ds::surfaces::StatusDot::new(c).size(5.0).show(ui);
                    let mut a = crate::FluentArgs::new();
                    a.set("n", warn.len() as i64);
                    a.set("what", tile_label(first, i18n).into_owned());
                    ui.label(text::small(
                        i18n.t_args("dash-warnings", Some(&a)).as_ref(),
                        &t,
                    ));
                }
            });
        });
        let _ = out;
    };
    let tabs = |ui: &mut egui::Ui, out: &mut ViewOut| {
        ui.horizontal(|ui| {
            if admin {
                let label = i18n.t("dash-thresholds");
                if crate::ds::widgets::Button::new(&label)
                    .kind(crate::ds::widgets::ButtonKind::Secondary)
                    .show(ui)
                    .clicked()
                {
                    out.thresholds = true;
                }
                ui.add_space(t.space[1]);
            }
            if servers.len() > 1 {
                egui::Frame::new()
                    .fill(t.card)
                    .stroke(egui::Stroke::new(1.0, t.line))
                    .corner_radius(t.radius.input)
                    .inner_margin(4)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            // a right-to-left parent lays them out from the right: reverse
                            // them so they read left to right
                            let rtl = ui.layout().prefer_right_to_left();
                            let order: Vec<usize> = if rtl {
                                (0..servers.len()).rev().collect()
                            } else {
                                (0..servers.len()).collect()
                            };
                            for i in order {
                                if server_tab(ui, &servers[i], i == selected, replica, &t).clicked()
                                {
                                    out.select = Some(i);
                                }
                            }
                        });
                    });
            }
        });
    };
    if wide {
        ui.horizontal(|ui| {
            header(ui, &mut out);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
                tabs(ui, &mut out);
            });
        });
    } else {
        header(ui, &mut out);
        ui.add_space(t.space[2]);
        // narrow pages scroll the server tabs sideways instead of growing the page wider
        // than the screen (design system v2: nothing outside the screen)
        egui::ScrollArea::horizontal()
            .id_salt("dash-server-tabs")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    tabs(ui, &mut out);
                });
            });
    }
    ui.add_space(t.space[3]);
    if srv.tiles.is_empty() {
        ui.label(text::small(i18n.t("dash-no-tiles").as_ref(), &t).color(t.dim));
        return out;
    }

    // --- KPI row
    let kpis = kpi_tiles(srv, replica);
    let gap = 12.0;
    if !kpis.is_empty() {
        // one joined strip with hairlines between the cells, as the mockup (preview 3);
        // narrow pages wrap into several strips
        let (cols, _) = crate::ds::layout::columns(ui.available_width(), 170.0, 0.0);
        let cols = cols.min(kpis.len()).max(1);
        for row in kpis.chunks(cols) {
            let strip = egui::Frame::new()
                .fill(t.card)
                .stroke(egui::Stroke::new(1.0, t.line))
                .corner_radius(t.radius.large)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let w = ui.available_width() / row.len() as f32;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (k, tile) in row.iter().enumerate() {
                            let idx = srv.tiles.iter().position(|x| std::ptr::eq(x, *tile));
                            let r = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(w);
                                        kpi(
                                            ui, tile, replica, i18n, now_unix_s, history, series,
                                            true,
                                        )
                                    },
                                )
                                .inner;
                            // the warn/alert tint of a cell, under its content
                            if let Some(c) = level_color(tile_level(tile, replica), &t) {
                                let rr = r.rect;
                                let radius = egui::CornerRadius {
                                    nw: if k == 0 { t.radius.large as u8 } else { 0 },
                                    sw: if k == 0 { t.radius.large as u8 } else { 0 },
                                    ne: if k + 1 == row.len() {
                                        t.radius.large as u8
                                    } else {
                                        0
                                    },
                                    se: if k + 1 == row.len() {
                                        t.radius.large as u8
                                    } else {
                                        0
                                    },
                                };
                                ui.painter().add(egui::Shape::rect_filled(
                                    rr,
                                    radius,
                                    crate::ds::color::alpha(c, 0.08),
                                ));
                            }
                            if k > 0 {
                                ui.painter().vline(
                                    r.rect.min.x,
                                    r.rect.y_range(),
                                    egui::Stroke::new(1.0, t.line),
                                );
                            }
                            if r.interact(egui::Sense::click()).clicked() {
                                out.open_tile = idx;
                            }
                        }
                    });
                });
            let _ = strip;
            ui.add_space(gap);
        }
    }

    // --- CPU 24 h chart | storage per mount
    let cpu = srv.tiles.iter().find(|x| x.metric == Metric::CpuPercent);
    let disks: Vec<&Tile> = srv
        .tiles
        .iter()
        .filter(|x| x.metric == Metric::Disk && has_data(x, replica))
        .collect();
    let services = srv
        .tiles
        .iter()
        .find(|x| x.metric == Metric::Services && !x.entities.is_empty());
    let rx = srv.tiles.iter().find(|x| x.metric == Metric::NetRx);
    let tx = srv.tiles.iter().find(|x| x.metric == Metric::NetTx);
    let left_w = if wide {
        (ui.available_width() - gap) * 0.66
    } else {
        ui.available_width()
    };
    let right_w = if wide {
        ui.available_width() - gap - left_w
    } else {
        ui.available_width()
    };
    let mut cpu_card = |ui: &mut egui::Ui| {
        let Some(tile) = cpu else { return };
        let Some(e) = tile.entities.first() else {
            return;
        };
        let mut v = String::new();
        format_tile_value(&mut v, tile, replica, lang, now_unix_s);
        let (n, unit) = crate::info_card::split_unit(&v);
        let mut a = crate::FluentArgs::new();
        a.set(
            "v",
            tile.warn.map_or_else(String::new, |w| format!("{w:.0} %")),
        );
        let legend = if tile.warn.is_some() {
            i18n.t_args("dash-legend-warn", Some(&a)).into_owned()
        } else {
            i18n.t("dash-legend").into_owned()
        };
        let title = i18n.t("dash-cpu-24h");
        card(ui, &title, Some(&legend), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(text::display(n, &t, false));
                ui.label(text::small(unit, &t).color(t.dim));
            });
            ui.add_space(t.space[0] * 1.5);
            let labels: [&str; 5] = ["−24 h", "−18 h", "−12 h", "−6 h", "0"];
            match series.get(e, history) {
                Some(s) => {
                    let level = tile_level(tile, replica);
                    crate::ds::data::AreaChart::new(("dash-cpu", e.id.as_str()), s)
                        .band(true)
                        .dots(true)
                        .threshold(tile.warn)
                        .y_range(0.0, 100.0)
                        .color(level_color(level, &t).unwrap_or(t.text))
                        .x_labels(&labels)
                        .height(220.0)
                        .show(ui);
                }
                None => {
                    ui.add_space(t.space[5]);
                    ui.label(text::small(i18n.t("dash-no-history").as_ref(), &t).color(t.dim));
                    ui.add_space(t.space[5]);
                }
            }
        });
    };
    let mut storage_card = |ui: &mut egui::Ui| {
        let warn = disks.iter().find_map(|d| d.warn);
        let note = warn.map(|w| {
            let mut a = crate::FluentArgs::new();
            a.set("v", format!("{w:.0} %"));
            i18n.t_args("dash-warn-at", Some(&a)).into_owned()
        });
        let title = i18n.t("dash-storage");
        card(ui, &title, note.as_deref(), |ui| {
            for d in &disks {
                let Some(s) = d.entities.first().and_then(|e| replica.view(e)) else {
                    continue;
                };
                let pct: f32 = s.state.parse().unwrap_or(0.0);
                let level = tile_level(d, replica);
                let label = tile_label(d, i18n);
                let mount = label.strip_prefix("Disk ").unwrap_or(&label).to_owned();
                ui.horizontal(|ui| {
                    ui.label(text::mono(&mount, &t));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let (Some(u), Some(sz)) =
                            (num_attr(s, "used_bytes"), num_attr(s, "size_bytes"))
                        {
                            ui.label(text::small(gb_pair(u, sz, lang), &t).color(t.dim));
                        }
                        let c = level_color(level, &t).unwrap_or(t.text);
                        ui.label(
                            egui::RichText::new(format!("{pct:.0} %"))
                                .font(text::font(text::Weight::Medium, t.size.small))
                                .color(c),
                        );
                    });
                });
                let mut bar = crate::ds::data::CellBar::new(pct, 36);
                if let Some(c) = level_color(level, &t) {
                    bar = bar.color(c);
                }
                bar.show(ui);
                ui.add_space(t.space[2]);
            }
        });
    };
    pair(
        ui,
        (wide, left_w, right_w, gap),
        cpu.filter(|x| has_data(x, replica))
            .map(|_| &mut cpu_card as &mut dyn FnMut(&mut egui::Ui)),
        (!disks.is_empty()).then_some(&mut storage_card as &mut dyn FnMut(&mut egui::Ui)),
    );

    // --- services | network
    let mut services_card = |ui: &mut egui::Ui| {
        let Some(tile) = services else { return };
        let rows = service_rows(tile, replica);
        let count = |s| rows.iter().filter(|r| r.status == s).count() as i64;
        let mut a = crate::FluentArgs::new();
        a.set("up", count(ServiceStatus::Up));
        a.set("down", count(ServiceStatus::Down));
        let note = i18n.t_args("dash-services-note", Some(&a)).into_owned();
        let title = i18n.t("dash-services");
        card(ui, &title, Some(&note), |ui| {
            let h_name = i18n.t("dash-col-service");
            let h_status = i18n.t("dash-col-status");
            let h_uptime = i18n.t("dash-col-uptime");
            let cols = [
                crate::ds::data::Col::text(&h_name, 3.0),
                crate::ds::data::Col::text(&h_status, 1.6),
                crate::ds::data::Col::num("CPU", 1.0),
                crate::ds::data::Col::num("RAM", 1.1),
                crate::ds::data::Col::num(&h_uptime, 1.2),
            ];
            let up = i18n.t("dash-svc-up");
            let down = i18n.t("dash-svc-down");
            let unknown = i18n.t("dash-svc-unknown");
            crate::ds::data::Table::new(&cols).rows(ui, rows.len(), |ui, r, c| {
                let row = &rows[r];
                let color = match row.status {
                    ServiceStatus::Up => t.ok,
                    ServiceStatus::Down => t.alert,
                    ServiceStatus::Unknown => t.dim,
                };
                match c {
                    0 => {
                        crate::ds::surfaces::StatusDot::new(color)
                            .size(5.0)
                            .show(ui);
                        ui.add_space(t.space[0]);
                        ui.add(egui::Label::new(text::mono(&row.name, &t)).truncate());
                    }
                    1 => {
                        let w = match row.status {
                            ServiceStatus::Up => &up,
                            ServiceStatus::Down => &down,
                            ServiceStatus::Unknown => &unknown,
                        };
                        crate::ds::surfaces::Pill::new(w, color).show(ui);
                    }
                    2 => {
                        let v = row.cpu.map_or("–".into(), |v| format!("{v:.1} %"));
                        ui.label(text::mono(v, &t));
                    }
                    3 => {
                        let v = row.mem_bytes.map_or("–".into(), |v| {
                            if v >= 1e9 {
                                format!("{:.1} GB", v / 1e9)
                            } else {
                                format!("{:.0} MB", v / 1e6)
                            }
                        });
                        ui.label(text::mono(v, &t));
                    }
                    _ => {
                        ui.label(text::mono(row.uptime.as_deref().unwrap_or("–"), &t));
                    }
                }
            });
        });
    };
    let mut network_card = |ui: &mut egui::Ui| {
        let iface = rx
            .or(tx)
            .and_then(|x| x.entities.first())
            .and_then(|e| replica.view(e))
            .and_then(|s| str_attr(s, "interface"))
            .map(str::to_owned);
        let mut title = i18n.t("dash-network").into_owned();
        if let Some(i) = iface {
            title = format!("{title} · {i}");
        }
        card(ui, &title, None, |ui| {
            for (tile, key) in [(rx, "dash-received"), (tx, "dash-sent")] {
                let Some(tile) = tile else { continue };
                let Some(e) = tile.entities.first() else {
                    continue;
                };
                let mut v = String::new();
                format_tile_value(&mut v, tile, replica, lang, now_unix_s);
                let (n, unit) = crate::info_card::split_unit(&v);
                ui.horizontal(|ui| {
                    ui.label(text::small(i18n.t(key).as_ref(), &t).color(t.dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(text::small(unit, &t).color(t.dim));
                        ui.label(
                            egui::RichText::new(n)
                                .font(text::font(text::Weight::Light, 22.0))
                                .color(t.text),
                        );
                    });
                });
                if let Some(s) = series.get(e, history) {
                    crate::ds::data::AreaChart::new(("dash-net", e.id.as_str()), s)
                        .dots(true)
                        .height(70.0)
                        .show(ui);
                }
                ui.add_space(t.space[2]);
            }
        });
    };
    pair(
        ui,
        (wide, left_w, right_w, gap),
        services.map(|_| &mut services_card as &mut dyn FnMut(&mut egui::Ui)),
        (rx.is_some_and(|x| has_data(x, replica)) || tx.is_some_and(|x| has_data(x, replica)))
            .then_some(&mut network_card as &mut dyn FnMut(&mut egui::Ui)),
    );

    // --- the other tiles (generic sensors, a second CPU...) in a column grid
    let shown_kpis: Vec<*const Tile> = kpis.iter().map(|x| *x as *const Tile).collect();
    let rest: Vec<(usize, &Tile)> = srv
        .tiles
        .iter()
        .enumerate()
        .filter(|(_, x)| {
            !shown_kpis.contains(&(*x as *const Tile))
                && !matches!(
                    x.metric,
                    Metric::Disk | Metric::Services | Metric::NetRx | Metric::NetTx
                )
                && !(x.metric == Metric::CpuPercent && cpu.is_some_and(|c| std::ptr::eq(c, *x)))
                && has_data(x, replica)
        })
        .collect();
    if !rest.is_empty() {
        let (cols, w) = crate::ds::layout::columns(ui.available_width(), 170.0, gap);
        for row in rest.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (idx, tile) in row {
                    let r = ui
                        .allocate_ui_with_layout(
                            egui::vec2(w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(w);
                                kpi(ui, tile, replica, i18n, now_unix_s, history, series, false)
                            },
                        )
                        .inner;
                    if r.interact(egui::Sense::click()).clicked() {
                        out.open_tile = Some(*idx);
                    }
                }
            });
            ui.add_space(gap);
        }
    }

    // --- footer
    let source = srv
        .tiles
        .iter()
        .flat_map(|x| x.entities.first())
        .next()
        .map_or_else(String::new, |e| {
            if e.source.0 == 0 {
                "Home Assistant".to_owned()
            } else {
                i18n.t("card-source-data").into_owned()
            }
        });
    let mut a = crate::FluentArgs::new();
    a.set("source", source);
    ui.add_space(t.space[0]);
    ui.label(text::small(i18n.t_args("dash-footer", Some(&a)).as_ref(), &t).color(t.faint));
    out
}

/// Two cards side by side (2 : 1) on wide pages, else stacked.
fn pair<'a>(
    ui: &mut egui::Ui,
    (wide, left_w, right_w, gap): (bool, f32, f32, f32),
    a: Option<&'a mut dyn FnMut(&mut egui::Ui)>,
    b: Option<&'a mut dyn FnMut(&mut egui::Ui)>,
) {
    match (a, b) {
        (Some(a), Some(b)) if wide => {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left_w);
                        a(ui);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(right_w);
                        b(ui);
                    },
                );
            });
            ui.add_space(gap);
        }
        (a, b) => {
            for f in [a, b].into_iter().flatten() {
                f(ui);
                ui.add_space(gap);
            }
        }
    }
}

/// "Ubuntu 24.04 · 4 cores" from the server's Glances system sensor, if any.
fn system_line<'a>(srv: &ServerDash, replica: &'a Replica) -> Option<&'a str> {
    let first = srv.tiles.iter().flat_map(|x| x.entities.first()).next()?;
    let object = first.id.as_str().split_once('.')?.1;
    let prefix = object.split('_').next()?;
    let id = EntityRef::new(first.source, &format!("sensor.{prefix}_system"));
    replica
        .view(&id)
        .map(|s| &*s.state)
        .filter(|s| !s.is_empty() && *s != "unavailable")
}

/// One server tab: a status dot and the name; the selected one has a panel fill.
fn server_tab(
    ui: &mut egui::Ui,
    s: &ServerDash,
    selected: bool,
    replica: &Replica,
    t: &crate::ds::Tokens,
) -> egui::Response {
    let sum = crate::overlay::server::summarize(s, replica);
    let g = ui.painter().layout_no_wrap(
        s.name.to_string(),
        text::font(text::Weight::Regular, t.size.body),
        t.text,
    );
    let h = t.touch(30.0);
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(g.size().x + 34.0, h), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, &*s.name));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, t.radius.button, t.panel);
    } else if resp.hovered() {
        p.rect_filled(rect, t.radius.button, crate::ds::color::alpha(t.panel, 0.5));
    }
    p.circle_filled(
        egui::pos2(rect.min.x + 14.0, rect.center().y),
        3.0,
        sum.status.dot_color(t),
    );
    p.galley(
        egui::pos2(rect.min.x + 24.0, rect.center().y - g.size().y / 2.0),
        g,
        if selected { t.text } else { t.dim },
    );
    resp
}

/// The KPI tiles' height, so a row lines up.
const KPI_H: f32 = 162.0;

/// A KPI tile for `tile` with its sub line and sparkline.
#[allow(clippy::too_many_arguments)]
fn kpi(
    ui: &mut egui::Ui,
    tile: &Tile,
    replica: &Replica,
    i18n: &I18n,
    now_unix_s: Option<i64>,
    history: &HistoryStore,
    series: &mut SeriesCache,
    bare: bool,
) -> egui::Response {
    let t = crate::ds::tokens(ui.ctx());
    let lang = i18n.lang();
    let mut v = String::new();
    format_tile_value(&mut v, tile, replica, lang, now_unix_s);
    let (n, unit) = if tile.metric == Metric::Uptime {
        (v.clone(), String::new())
    } else {
        crate::info_card::split_unit(&v)
    };
    let label = tile_label(tile, i18n);
    let level = tile_level(tile, replica);
    let state = tile.entities.first().and_then(|e| replica.view(e));
    let spark = match (tile.metric, tile.entities.first()) {
        (Metric::Uptime | Metric::Services, _) | (_, None) => Vec::new(),
        (_, Some(e)) => series.recent(e, history, 60),
    };
    let sub = match tile.metric {
        Metric::RamPercent => state
            .and_then(|s| Some((num_attr(s, "used_bytes")?, num_attr(s, "total_bytes")?)))
            .map(|(u, tot)| gb_pair(u, tot, lang)),
        Metric::Temperature | Metric::CpuPercent | Metric::Disk => tile.warn.map(|w| {
            let mut a = crate::FluentArgs::new();
            a.set(
                "v",
                format!("{w:.0} {}", if unit.is_empty() { "" } else { &unit })
                    .trim_end()
                    .to_owned(),
            );
            i18n.t_args("dash-warn-at", Some(&a)).into_owned()
        }),
        Metric::Load => Some(i18n.t("dash-load-sub").into_owned()),
        Metric::Uptime => Some(i18n.t("dash-uptime-sub").into_owned()),
        _ => None,
    };
    // big numbers from 10 up without decimals, as the mockup ("71 °C")
    let n = match n.replace(',', ".").parse::<f64>() {
        Ok(x) if x.abs() >= 10.0 && tile.metric != Metric::Uptime => format!("{x:.0}"),
        _ => n,
    };
    let mut k = crate::ds::data::KpiTile::new(&label, metric_icon(tile.metric), &n, &unit)
        .status(level_color(level, &t))
        .min_height(KPI_H);
    if bare {
        k = k.bare();
    }
    if let Some(s) = &sub {
        k = k.sub_line(s);
    }
    if spark.len() >= 2 {
        k = k.spark(&spark);
    }
    k.show(ui)
}
