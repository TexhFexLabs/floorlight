//! The component gallery (P8.1.9, design spec §4.6): every design-system component in its
//! states, with a theme, motion and density switcher, the three breakpoint frames and the
//! icon set. Native `floorlight --gallery`, web `?gallery=1`. It stays as a developer tool
//! and is the first preview's subject.

use egui::{Color32, Rect, Ui, pos2, vec2};
use floorlight_protocol::theme::ThemePalette;

use super::data::{AreaChart, CellBar, Col, KpiTile, Series, Sparkline, Table};
use super::icon::{self, Icon};
use super::layout::Breakpoint;
use super::nav::{Header, NavItem, NavRail, SideGroup, SideItem, SideNav, TabBar};
use super::surfaces::{
    Avatar, Banner, BannerKind, Card, Chip, DirtyBar, EmptyState, KeyValueGrid, Pill, Section,
    Skeleton, StatusDot, Toast,
};
use super::text;
use super::widgets::{
    Button, ButtonKind, ButtonSize, Checkbox, CodeInput, IconButton, Segmented, SegmentedBar,
    Slider, SliderStyle, Stepper, SwatchRow, Switch, TextField,
};
use super::{Density, MotionMode, Tokens};

/// The built-in theme files (the core host's copies), parsed for the gallery and the
/// contrast tests.
const THEMES: [&str; 11] = [
    include_str!("../../../app/themes/mono-dark.toml"),
    include_str!("../../../app/themes/mono-light.toml"),
    include_str!("../../../app/themes/obsidian.toml"),
    include_str!("../../../app/themes/papier.toml"),
    include_str!("../../../app/themes/graphit-lime.toml"),
    include_str!("../../../app/themes/terminal.toml"),
    include_str!("../../../app/themes/ember.toml"),
    include_str!("../../../app/themes/blueprint-nacht.toml"),
    include_str!("../../../app/themes/neon.toml"),
    include_str!("../../../app/themes/fjord.toml"),
    include_str!("../../../app/themes/sand.toml"),
];

/// The nine built-in palettes, parsed like the core host does (the given keys, the rest
/// derived).
pub fn builtin_palettes() -> Vec<ThemePalette> {
    THEMES
        .iter()
        .map(|text| {
            let get = |k: &str| {
                text.lines()
                    .find(|l| l.split('=').next().is_some_and(|x| x.trim() == k))
                    .and_then(|l| l.split('"').nth(1))
            };
            let hex = |k: &str| {
                let s = get(k).unwrap_or("#000000").trim_start_matches('#');
                floorlight_protocol::theme::rgb(u32::from_str_radix(s, 16).unwrap_or(0))
            };
            let mut p = ThemePalette {
                name: get("name").unwrap_or("?").into(),
                dark: !text.contains("dark = false"),
                mono: get("font") == Some("mono"),
                background: hex("background"),
                wall: hex("wall"),
                floor: hex("floor"),
                block: hex("block"),
                edge: hex("edge"),
                accent: hex("accent"),
                text: hex("text"),
                panel: hex("panel"),
                warn: hex("warn"),
                surface: hex("surface"),
                card: hex("card"),
                dim: hex("dim"),
                faint: hex("faint"),
                on_accent: hex("on_accent"),
                ok: hex("ok"),
                alert: hex("alert"),
                info: hex("info"),
                glow: hex("glow"),
                outdoor_floor: hex("outdoor_floor"),
                edge_glow: text
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("edge_glow"))
                    .and_then(|v| v.trim().strip_prefix('=')?.trim().parse::<f32>().ok())
                    .unwrap_or(0.0),
                extra: Vec::new(),
            };
            p.derive_missing(|k| get(k).is_some());
            // the named extra colours of ADR 0056 (`#rrggbbaa`)
            if let Some(g) = get("glass").map(|v| v.trim_start_matches('#'))
                && g.len() == 8
                && let Ok(v) = u32::from_str_radix(g, 16)
            {
                let mut col = floorlight_protocol::theme::rgb(v >> 8);
                col[3] = (v & 0xff) as f32 / 255.0;
                p.extra.push(("glass".into(), col));
            }
            p
        })
        .collect()
}

/// The gallery's two pages (P8.10.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GalleryPage {
    Components,
    /// The object catalogue, one group at a time, each turnable.
    Objects,
}

/// A catalogue object's display name in the gallery: its id with spaces.
fn object_name(id: &str) -> String {
    id.replace('_', " ")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Frame {
    Desktop,
    Compact,
    Phone,
}

/// The gallery's own state (the controls' values).
pub struct Gallery {
    palettes: Vec<ThemePalette>,
    theme: usize,
    motion: MotionMode,
    density: Density,
    seg: u8,
    bar: [usize; 3],
    switch: bool,
    check: bool,
    swatch: Option<Color32>,
    slider: f32,
    bright: f32,
    kelvin: f32,
    step: f32,
    text: String,
    mono: String,
    pass: String,
    code: String,
    page: u8,
    side: u8,
    frame: Frame,
    chart_rev: u64,
    view: GalleryPage,
    object_group: usize,
    /// The shared turn of every object view (drag on any of them).
    object_yaw: f32,
    object_pitch: f32,
    object_meshes: Vec<(
        &'static floorlight_house::presets::Preset,
        super::object_view::PresetMesh,
    )>,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            palettes: builtin_palettes(),
            theme: 0,
            motion: MotionMode::Subtle,
            density: Density::Mouse,
            seg: 0,
            bar: [0; 3],
            switch: true,
            check: true,
            swatch: None,
            slider: 40.0,
            bright: 78.0,
            kelvin: 2700.0,
            step: 21.5,
            text: String::new(),
            mono: "light.wohnzimmer_decke".into(),
            pass: "secret".into(),
            code: "1234".into(),
            page: 0,
            side: 0,
            frame: Frame::Desktop,
            chart_rev: 1,
            view: GalleryPage::Components,
            object_group: 0,
            object_yaw: -0.6,
            object_pitch: 0.5,
            object_meshes: Vec::new(),
        }
    }
}

impl Gallery {
    /// The page shown (P8.10.2: `--gallery-objects`, `?gallery=objects`).
    pub fn set_page(&mut self, page: GalleryPage) {
        self.view = page;
    }

    /// The theme in use (its index into the built-ins).
    pub fn set_theme(&mut self, i: usize) {
        self.theme = i.min(self.palettes.len().saturating_sub(1));
    }

    /// Applies the chosen theme, motion and density when they differ from the stored
    /// tokens (the core host's theme messages do not override the gallery).
    fn apply(&self, ctx: &egui::Context) {
        let p = &self.palettes[self.theme];
        let t = Tokens::from_palette(p, self.density, self.motion);
        if super::tokens(ctx) != t {
            crate::ds::apply(ctx, &t, crate::app::theme::visuals(p));
        }
    }

    /// Draws the gallery over the whole window.
    pub fn show(&mut self, root: &mut Ui) {
        self.apply(root.ctx());
        let t = super::tokens(root.ctx());
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.bg).inner_margin(t.space[5]))
            .show(root, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(t.space[2], t.space[2]);
                    self.controls(ui);
                    ui.add_space(t.space[5]);
                    if self.view == GalleryPage::Objects {
                        self.objects(ui);
                        return;
                    }
                    self.inputs(ui);
                    ui.add_space(t.space[5]);
                    self.surfaces(ui);
                    ui.add_space(t.space[5]);
                    self.data(ui);
                    ui.add_space(t.space[5]);
                    self.navigation(ui);
                    ui.add_space(t.space[5]);
                    self.icons(ui);
                });
            });
    }

    fn heading(ui: &mut Ui, eyebrow: &str, title: &str) {
        let t = super::tokens(ui.ctx());
        ui.label(text::eyebrow(eyebrow, &t));
        ui.label(text::display(title, &t, true));
        ui.add_space(t.space[1]);
    }

    fn controls(&mut self, ui: &mut Ui) {
        Self::heading(ui, "floorlight · design system", "Component gallery");
        let names: Vec<&str> = self.palettes.iter().map(|p| &*p.name).collect();
        let (mut b0, mut b1, mut b2) = (
            self.theme,
            motion_index(self.motion),
            usize::from(self.density == Density::Touch),
        );
        let mut page = usize::from(self.view == GalleryPage::Objects);
        let changed = SegmentedBar::new("gallery-controls")
            .group("Page", &mut page, &["Components", "Objects"])
            .group("Theme", &mut b0, &names)
            .group("Motion", &mut b1, &["Subtle", "Expressive", "Reduced"])
            .group("Density", &mut b2, &["Mouse", "Touch"])
            .show(ui)
            .changed();
        if changed {
            self.view = if page == 1 {
                GalleryPage::Objects
            } else {
                GalleryPage::Components
            };
            self.theme = b0;
            self.motion = [
                MotionMode::Subtle,
                MotionMode::Expressive,
                MotionMode::Reduced,
            ][b1];
            self.density = if b2 == 1 {
                Density::Touch
            } else {
                Density::Mouse
            };
        }
    }

    fn inputs(&mut self, ui: &mut Ui) {
        Self::heading(ui, "Inputs", "Buttons and controls");
        for enabled in [true, false] {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    Button::new("Speichern").kind(ButtonKind::Primary).show(ui); // i18n-ok: a gallery sample label
                    Button::new("Verwerfen").show(ui); // i18n-ok: a gallery sample label
                    Button::new("Ghost").kind(ButtonKind::Ghost).show(ui); // i18n-ok: a gallery sample label
                    Button::new("Entfernen") // i18n-ok: a gallery sample label
                        .kind(ButtonKind::Danger)
                        .icon(Icon::Trash2)
                        .show(ui);
                    Button::new("Klein") // i18n-ok: a gallery sample label
                        .size(ButtonSize::S)
                        .icon(Icon::Plus)
                        .show(ui);
                    Button::new("Groß") // i18n-ok: a gallery sample label
                        .size(ButtonSize::L)
                        .icon(Icon::Download)
                        .show(ui);
                    Button::new("Ausgewählt").selected(true).show(ui); // i18n-ok: a gallery sample label
                    IconButton::new(Icon::X).tooltip("Schließen").show(ui);
                    IconButton::new(Icon::Compass)
                        .glass()
                        .tooltip("Norden")
                        .show(ui);
                    IconButton::new(Icon::Layers)
                        .glass()
                        .selected(true)
                        .show(ui);
                    IconButton::new(Icon::Bell).size(44.0).show(ui);
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            let opts = [(0u8, "Auto"), (1, "Hoch"), (2, "Niedrig")];
            Segmented::new("gallery-walls", &mut self.seg, &opts)
                .head("Wände")
                .show(ui);
            Switch::new(&mut self.switch).show(ui);
            Checkbox::new(&mut self.check, "Mit Geheimnissen").show(ui);
            let sw = [
                Color32::from_rgb(0xff, 0xd5, 0x9a),
                Color32::from_rgb(0xff, 0x8a, 0x3d),
                Color32::from_rgb(0x7c, 0xb7, 0xff),
                Color32::from_rgb(0x4a, 0xde, 0x80),
                Color32::from_rgb(0xf0, 0x44, 0x38),
            ];
            SwatchRow::new(&mut self.swatch, &sw).show(ui);
        });
        ui.label(text::eyebrow("3D bottom bar", &super::tokens(ui.ctx())));
        let [a, b, c] = &mut self.bar;
        SegmentedBar::new("gallery-bar")
            .group("Etage", a, &["Alle", "EG", "OG"])
            .group("Heatmap", b, &["Aus", "Temperatur", "Feuchte", "CO₂"])
            .group("Wände", c, &["Auto", "Hoch", "Niedrig"])
            .show(ui);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                Slider::new(&mut self.slider, 0.0..=100.0)
                    .width(260.0)
                    .suffix(" %")
                    .show(ui);
                Slider::new(&mut self.bright, 1.0..=100.0)
                    .style(SliderStyle::BrightnessBar)
                    .width(260.0)
                    .suffix(" %")
                    .show(ui);
                let temp = [
                    Color32::from_rgb(0xff, 0xa7, 0x57),
                    Color32::from_rgb(0xff, 0xe4, 0xc4),
                    Color32::from_rgb(0xd6, 0xe6, 0xff),
                ];
                Slider::new(&mut self.kelvin, 2000.0..=6500.0)
                    .style(SliderStyle::Gradient(&temp))
                    .width(260.0)
                    .suffix(" K")
                    .show(ui);
            });
            ui.vertical(|ui| {
                let fmt = |v: f32| format!("{v:.1} °C");
                Stepper::new(&mut self.step, 0.5, 5.0..=30.0, &fmt).show(ui);
                CodeInput::new(&mut self.code, egui::Id::unique("gallery-code")).show(ui);
            });
            ui.vertical(|ui| {
                TextField::new(&mut self.text)
                    .placeholder("Gerätename")
                    .width(240.0)
                    .show(ui);
                TextField::new(&mut self.mono).mono().width(240.0).show(ui);
                TextField::new(&mut self.pass)
                    .password()
                    .width(240.0)
                    .show(ui);
            });
        });
    }

    fn surfaces(&mut self, ui: &mut Ui) {
        let t = super::tokens(ui.ctx());
        Self::heading(ui, "Surfaces", "Cards, sections, banners");
        ui.horizontal_wrapped(|ui| {
            Pill::new("Online", t.ok).show(ui);
            Pill::new("Warnung", t.warn).show(ui);
            Pill::new("Offen", t.alert).show(ui);
            Pill::new("Info", t.info).show(ui);
            Chip::new("light.wohnzimmer_decke").mono().show(ui);
            Chip::new("Home Assistant").dot(t.ok).show(ui);
            StatusDot::new(t.ok).show(ui);
            StatusDot::new(t.warn).show(ui);
            StatusDot::new(t.alert).show(ui);
            Avatar::new("FK").show(ui);
            Skeleton::new(120.0, 14.0).show(ui);
        });
        ui.columns(2, |cols| {
            Section::new("Dieses Gerät").show(&mut cols[0], |ui| {
                KeyValueGrid::new(&[
                    ("Rolle", "Hub mit App", false),
                    ("Version", "1.0.0", true),
                    ("Adresse", "192.168.1.212:7420", true),
                    ("Hub", "Verbunden", false),
                ])
                .show(ui);
                Section::separator(ui);
                super::layout::row(ui, "Bewegung", Some("Animationen der Oberfläche"), |ui| {
                    let opts = [
                        (MotionMode::Subtle, "Dezent"),
                        (MotionMode::Expressive, "Lebhaft"),
                    ];
                    let mut m = self.motion;
                    Segmented::new("gallery-motion-row", &mut m, &opts).show(ui);
                });
            });
            Card::new().show(&mut cols[1], |ui| {
                EmptyState::new(
                    Icon::Search,
                    "Nichts gefunden",
                    "Andere Suchbegriffe probieren",
                )
                .action("Filter zurücksetzen")
                .show(ui);
            });
        });
        for (k, s) in [
            (BannerKind::Info, "Verbinde mit dem Hub …"),
            (BannerKind::Ok, "Wieder verbunden"),
            (BannerKind::Warn, "Home Assistant antwortet langsam"),
            (BannerKind::Alert, "Verbindung zum Hub verloren"),
        ] {
            Banner::new(k, s).action("Erneut").show(ui);
        }
        Toast::new(BannerKind::Ok, "Gespeichert").show(ui);
        DirtyBar::new(true, "Ungespeicherte Änderungen", "Verwerfen", "Speichern").show(ui);
    }

    fn data(&mut self, ui: &mut Ui) {
        let t = super::tokens(ui.ctx());
        Self::heading(ui, "Data", "Charts and tables");
        let mean: Vec<f32> = (0..96)
            .map(|i| 34.0 + (i as f32 * 0.21).sin() * 9.0 + (i as f32 * 0.05).cos() * 6.0)
            .collect();
        let min: Vec<f32> = mean.iter().map(|v| v - 8.0).collect();
        let max: Vec<f32> = mean.iter().map(|v| v + 9.0).collect();
        ui.horizontal_wrapped(|ui| {
            for (label, icon_, v, unit, st) in [
                ("CPU", Icon::Cpu, "34", "%", None),
                ("RAM", Icon::MemoryStick, "61", "%", None),
                ("Temperatur", Icon::Thermometer, "71", "°C", Some(t.warn)),
                ("Uptime", Icon::Clock, "12 d 4 h", "", None),
            ] {
                ui.allocate_ui(vec2(180.0, 140.0), |ui| {
                    KpiTile::new(label, icon_, v, unit)
                        .sub_line("Ø 24 h 29 %")
                        .spark(&mean[60..])
                        .status(st)
                        .show(ui);
                });
            }
        });
        Card::new().large().show(ui, |ui| {
            ui.label(text::title("CPU · 24 h", &t));
            AreaChart::new(
                "gallery-cpu",
                Series {
                    mean: &mean,
                    min: &min,
                    max: &max,
                    rev: self.chart_rev,
                },
            )
            .y_range(0.0, 100.0)
            .threshold(Some(80.0))
            .x_labels(&["−24 h", "−18 h", "−12 h", "−6 h", "jetzt"])
            .show(ui);
        });
        ui.horizontal(|ui| {
            Sparkline::new(&mean).show(ui);
            Sparkline::new(&mean[40..]).color(t.ok).show(ui);
        });
        ui.label(text::small("/var/lib/vz · 67 %", &t));
        CellBar::new(67.0, 40).show(ui);
        let cols = [
            Col::text("Dienst", 3.0),
            Col::text("Status", 2.0),
            Col::num("CPU", 1.0),
            Col::num("RAM", 1.0),
        ];
        let rows = [
            ("home_assistant", "Läuft", "4,2 %", "1,1 GB"),
            ("jellyfin", "Läuft", "1,0 %", "820 MB"),
            ("backup", "Gestoppt", "–", "–"),
        ];
        Table::new(&cols).rows(ui, rows.len(), |ui, r, c| {
            let row = rows[r];
            match c {
                0 => {
                    ui.label(text::body(row.0, &t));
                }
                1 => {
                    let col = if row.1 == "Läuft" { t.ok } else { t.alert };
                    Pill::new(row.1, col).show(ui);
                }
                2 => {
                    ui.label(text::mono(row.2, &t));
                }
                _ => {
                    ui.label(text::mono(row.3, &t));
                }
            }
        });
    }

    fn navigation(&mut self, ui: &mut Ui) {
        let t = super::tokens(ui.ctx());
        Self::heading(ui, "Navigation", "Rail, header, tabs");
        let opts = [
            (Frame::Desktop, "Desktop"),
            (Frame::Compact, "Compact"),
            (Frame::Phone, "Phone"),
        ];
        Segmented::new("gallery-frame", &mut self.frame, &opts).show(ui);
        let (w, h) = match self.frame {
            Frame::Desktop => (1100.0_f32.min(ui.available_width()), 480.0),
            Frame::Compact => (800.0_f32.min(ui.available_width()), 480.0),
            Frame::Phone => (390.0, 520.0),
        };
        let bp = Breakpoint::of(vec2(
            w,
            if self.frame == Frame::Compact {
                480.0
            } else {
                900.0
            },
        ));
        let (outer, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
        ui.painter().rect_filled(outer, t.radius.large, t.bg);
        ui.painter().rect_stroke(
            outer,
            t.radius.large,
            egui::Stroke::new(1.0, t.line2),
            egui::StrokeKind::Inside,
        );
        let items = [
            NavItem {
                id: 0u8,
                icon: Icon::Box,
                label: "3D",
            },
            NavItem {
                id: 1,
                icon: Icon::LayoutGrid,
                label: "Dashboard",
            },
            NavItem {
                id: 2,
                icon: Icon::List,
                label: "Liste",
            },
            NavItem {
                id: 3,
                icon: Icon::PencilRuler,
                label: "Editor",
            },
        ];
        let bottom = [
            NavItem {
                id: 4u8,
                icon: Icon::Palette,
                label: "Theme",
            },
            NavItem {
                id: 5,
                icon: Icon::SlidersHorizontal,
                label: "Einstellungen",
            },
        ];
        let inner = outer.shrink(1.0);
        let mut ui2 = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        ui2.set_clip_rect(inner);
        if bp == Breakpoint::Phone {
            let tabs = Rect::from_min_max(
                pos2(inner.min.x, inner.max.y - TabBar::<u8>::HEIGHT),
                inner.max,
            );
            if let Some(id) = TabBar::new(&items[..3], Some(self.page)).show(&mut ui2, tabs) {
                self.page = id;
            }
        } else {
            let rail = Rect::from_min_size(inner.min, vec2(bp.rail(), inner.height()));
            if let Some(id) = NavRail::new(&items, &bottom, Some(self.page))
                .status(t.ok, "Verbunden")
                .show(&mut ui2, rail)
            {
                self.page = id;
            }
            let head = Rect::from_min_max(
                pos2(rail.max.x, inner.min.y),
                pos2(inner.max.x, inner.min.y + bp.header()),
            );
            Header {
                house: "Unser Zuhause",
                page: "3D",
                search_hint: "Geräte, Räume und Entitäten suchen",
                shortcut: "Ctrl K",
                ha_label: "Home Assistant",
                ha_status: t.ok,
                notices: 3,
                initials: "FK",
                device: "MacBook Pro",
                role: "Admin · Hub mit App",
                version_mismatch: None,
                traffic_lights: None,
            }
            .show(&mut ui2, head);
        }
        ui.add_space(t.space[3]);
        let local = [
            SideItem {
                id: 0u8,
                icon: Icon::Monitor,
                label: "Dieses Gerät",
                badge: None,
            },
            SideItem {
                id: 1,
                icon: Icon::House,
                label: "Home Assistant",
                badge: None,
            },
        ];
        let hub = [
            SideItem {
                id: 2u8,
                icon: Icon::Server,
                label: "Hub",
                badge: None,
            },
            SideItem {
                id: 3,
                icon: Icon::Smartphone,
                label: "Geräte",
                badge: Some("4"),
            },
            SideItem {
                id: 4,
                icon: Icon::History,
                label: "Backups",
                badge: None,
            },
        ];
        let groups = [
            SideGroup {
                title: "Lokal",
                items: &local,
            },
            SideGroup {
                title: "Hub-weit · Admin",
                items: &hub,
            },
        ];
        ui.allocate_ui(vec2(260.0, 400.0), |ui| {
            if let Some(id) =
                SideNav::new("Einstellungen", "MacBook Pro", &groups, Some(self.side)).show(ui)
            {
                self.side = id;
            }
        });
    }

    /// The catalogue objects of one group, each in a card that turns on drag (P8.10.2).
    fn objects(&mut self, ui: &mut Ui) {
        use super::object_view::{PresetMesh, ViewColors, paint};
        use floorlight_house::presets::{Group, catalogue};
        let t = super::tokens(ui.ctx());
        Self::heading(ui, "Objects · catalogue", "Object catalogue");
        let names: Vec<String> = Group::CATALOGUE
            .iter()
            .map(|g| {
                let k = g.key();
                k[..1].to_uppercase() + &k[1..]
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut group = self.object_group.min(names.len() - 1);
        SegmentedBar::new("gallery-objects")
            .group("Group", &mut group, &names)
            .show(ui);
        self.object_group = group;
        ui.label(text::small(
            "Drag a view to turn every object. The real look (light, edges, Ultra) is in the demo house.",
            &t,
        ));
        if self.object_meshes.is_empty() {
            self.object_meshes = catalogue().map(|p| (p, PresetMesh::build(p))).collect();
        }
        let palette = &self.palettes[self.theme];
        let colors = ViewColors {
            body: super::color::from_linear(palette.block),
            glow: super::color::from_linear(palette.glow),
            shade: t.bg,
        };
        let want = Group::CATALOGUE[group];
        let shown: Vec<usize> = (0..self.object_meshes.len())
            .filter(|&i| self.object_meshes[i].0.group == want)
            .collect();
        let (n, w) = super::layout::columns(ui.available_width(), 220.0, t.space[2]);
        let h = (w * 0.8).round();
        let mut drag = egui::Vec2::ZERO;
        for row in shown.chunks(n) {
            ui.horizontal(|ui| {
                for &i in row {
                    let (p, mesh) = &self.object_meshes[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), egui::Sense::drag());
                    drag += resp.drag_delta();
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, t.radius.section, t.card);
                    painter.rect_stroke(
                        rect,
                        t.radius.section,
                        egui::Stroke::new(1.0, t.line),
                        egui::StrokeKind::Inside,
                    );
                    let stage = rect.shrink(t.space[3]).with_max_y(rect.max.y - 46.0);
                    paint(
                        &painter,
                        stage,
                        mesh,
                        self.object_yaw,
                        self.object_pitch,
                        colors,
                    );
                    let (sw, sd, sh) = p.default_size;
                    painter.text(
                        pos2(rect.min.x + t.space[3], rect.max.y - 42.0),
                        egui::Align2::LEFT_TOP,
                        object_name(p.id),
                        egui::FontId::proportional(t.size.body),
                        t.text,
                    );
                    painter.text(
                        pos2(rect.min.x + t.space[3], rect.max.y - 22.0),
                        egui::Align2::LEFT_TOP,
                        format!("{sw:.2} × {sd:.2} × {sh:.2} m"),
                        egui::FontId::monospace(t.size.small),
                        t.dim,
                    );
                }
            });
        }
        if drag != egui::Vec2::ZERO {
            self.object_yaw += drag.x * 0.01;
            self.object_pitch = (self.object_pitch + drag.y * 0.01).clamp(0.05, 1.45);
        }
    }

    fn icons(&mut self, ui: &mut Ui) {
        let t = super::tokens(ui.ctx());
        Self::heading(ui, "Icons", "The vector set");
        let (n, w) = super::layout::columns(ui.available_width(), 96.0, t.space[2]);
        for row in Icon::ALL.chunks(n) {
            ui.horizontal(|ui| {
                for &i in row {
                    ui.allocate_ui(vec2(w, 64.0), |ui| {
                        ui.set_width(w);
                        ui.vertical_centered(|ui| {
                            icon::show(ui, i, 22.0, t.text);
                            ui.label(text::small(i.name(), &t));
                        });
                    });
                }
            });
        }
    }
}

fn motion_index(m: MotionMode) -> usize {
    match m {
        MotionMode::Subtle => 0,
        MotionMode::Expressive => 1,
        MotionMode::Reduced => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_renders_without_panic_in_all_themes() {
        for theme in 0..6 {
            for size in [vec2(1440.0, 900.0), vec2(390.0, 844.0)] {
                let ctx = egui::Context::default();
                crate::ds::apply(&ctx, &Tokens::fallback(), egui::Visuals::dark());
                let mut g = Gallery::default();
                g.set_theme(theme);
                for _ in 0..2 {
                    let raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(raw, |ui| g.show(ui));
                    out.textures_delta.clear();
                }
                let bg = crate::ds::color::from_linear(g.palettes[theme].background);
                assert_eq!(
                    crate::ds::tokens(&ctx).bg,
                    bg,
                    "the gallery applied its theme"
                );
            }
        }
    }

    fn texts(shapes: &[egui::Shape], out: &mut Vec<String>) {
        for s in shapes {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v) => texts(v, out),
                _ => {}
            }
        }
    }

    /// P8.10.2: the Objects tab shows every catalogue object, one group at a time.
    #[test]
    fn gallery_objects_tab_lists_every_catalogue_object() {
        use floorlight_house::presets::{Group, catalogue};
        let ctx = egui::Context::default();
        crate::ds::apply(&ctx, &Tokens::fallback(), egui::Visuals::dark());
        let mut g = Gallery {
            view: GalleryPage::Objects,
            ..Default::default()
        };
        let mut seen = Vec::new();
        for (gi, group) in Group::CATALOGUE.iter().enumerate() {
            g.object_group = gi;
            let mut painted = Vec::new();
            for _ in 0..2 {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440.0, 4000.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| g.show(ui));
                out.textures_delta.clear();
                painted.clear();
                let shapes: Vec<_> = out.shapes.into_iter().map(|c| c.shape).collect();
                texts(&shapes, &mut painted);
            }
            for d in catalogue().filter(|d| d.group == *group) {
                let name = object_name(d.id);
                assert!(painted.contains(&name), "{name} in {group:?}");
                seen.push(d.id);
            }
        }
        assert_eq!(seen.len(), catalogue().count());
    }
}
