//! The 2D pass: the whole egui frame (chrome, pages, panels, overlays) and its paint.

use super::*;

/// Runs and paints the 2D layer onto `view` (after the 3D pass, `LoadOp::Load`).
/// Returns the command buffers and when egui wants the next repaint, if soon.
#[allow(clippy::too_many_arguments)]
/// The 2D layer of one frame (no GPU): overlays, chrome, panels and windows.
/// The device's name full screen while an admin identifies it (P10.5.4): a pulsing
/// accent frame, steady with reduced motion. Gone after [`IDENTIFY_MS`].
pub(super) fn identify_overlay(ctx: &egui::Context, ui: &mut UiState, now_ms: u64) {
    let Some(until) = ui.identify_until else {
        return;
    };
    if now_ms >= until {
        ui.identify_until = None;
        return;
    }
    let t = crate::ds::tokens(ctx);
    let screen = ctx.content_rect();
    let reduced = t.motion == crate::ds::MotionMode::Reduced;
    let left = until - now_ms;
    let pulse = if reduced {
        1.0
    } else {
        let phase = (IDENTIFY_MS - left) as f32 / 1000.0 * std::f32::consts::TAU;
        0.55 + 0.45 * phase.cos()
    };
    egui::Area::new(egui::Id::unique("identify-overlay"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |a| {
            let p = a.painter();
            p.rect_filled(screen, 0.0, t.bg.gamma_multiply(0.88));
            p.rect_stroke(
                screen.shrink(6.0),
                12.0,
                egui::Stroke::new(8.0, t.accent.gamma_multiply(pulse)),
                egui::StrokeKind::Inside,
            );
            let mut child = a.new_child(egui::UiBuilder::new().max_rect(screen).layout(
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
            ));
            child.vertical_centered(|c| {
                c.add_space((screen.height() / 2.0 - 60.0).max(0.0));
                c.label(crate::ds::text::eyebrow(
                    ui.i18n.t("identify-title").as_ref(),
                    &t,
                ));
                c.add_space(t.space[2]);
                c.label(
                    egui::RichText::new(&ui.identify_name)
                        .font(crate::ds::text::font(
                            crate::ds::text::Weight::Regular,
                            56.0,
                        ))
                        .color(t.text),
                );
            });
        });
    if reduced {
        ctx.request_repaint_after(std::time::Duration::from_millis(left));
    } else {
        ctx.request_repaint();
    }
}

pub(super) fn build_ui(
    ctx: &egui::Context,
    raw: egui::RawInput,
    ui: &mut UiState,
    frame: EguiFrame<'_>,
    info: UiInfo,
    host: &mut dyn Host,
) -> (egui::FullOutput, Option<PanelOutput>) {
    let connection = frame.app.replica.connection();
    let UiInfo {
        rss,
        gpu_bytes,
        background,
        unix_ms,
    } = info;
    let mut panel_out = None;
    let EguiFrame {
        app,
        house,
        house_rev,
        mut editor,
        now_ms,
        overlays,
        overlay_memory,
        overlay_cmds,
        overlay_open,
        overlay_dashboard,
        prefs,
        artwork,
        heat_sources,
        heat_rooms,
        heat_entries,
        mut presence,
    } = frame;
    let mut raw = raw;
    if std::mem::take(&mut ui.inject_escape) {
        raw.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    ui.osk.inject(ctx, &mut raw);
    let mut full = ctx.run_ui(raw, |root| {
        ui.osk.begin_frame(root.ctx());
        if let Some(g) = ui.gallery.as_mut() {
            g.show(root);
            ui.osk.show(root, &ui.i18n, ui.kiosk);
            ui.osk.end_frame(root.ctx());
            return;
        }
        let bp = crate::ds::layout::Breakpoint::of(root.ctx().content_rect().size());
        let density = crate::ds::layout::Density::of(ui.kiosk, bp, ui.last_touch);
        crate::ds::set_density(root.ctx(), density);
        let tk = crate::ds::tokens(root.ctx());
        let admin = app.replica.role() == Some(floorlight_protocol::Role::Admin);
        let show_editor = admin && (!ui.kiosk || ui.touch_editor);

        // overlays stay behind the docked detail panel or sheet (last frame's rect)
        let overlay_clip = overlay_clip(root.ctx().content_rect(), ui.panel_rect);
        // the 1.3 feature layer (fields of view) under presence and the overlays
        if presence.is_some() {
            let vp = root.ctx().content_rect().size();
            let view_proj = app.camera.view_proj(Vec2::new(vp.x, vp.y));
            ui.layer.draw(
                root.ctx(),
                house,
                &app.replica,
                view_proj,
                &|f| app.floor_lift(f),
                &tk,
                overlay_clip,
                &ui.i18n,
                unix_ms,
            );
        }
        // presence under the overlays (P7.3.1, P7.3.2)
        if let Some(p) = presence.as_deref_mut() {
            let vp = root.ctx().content_rect().size();
            let view_proj = app.camera.view_proj(Vec2::new(vp.x, vp.y));
            p.draw(
                root.ctx(),
                &app.replica,
                view_proj,
                &|f| app.floor_lift(f),
                &tk,
                overlay_clip,
            );
        }
        // behind everything else (Order::Background), after the 3D pass
        if let Some(set) = overlays {
            let mut octx = OverlayCtx {
                id: OverlayId(0),
                replica: &app.replica,
                i18n: &ui.i18n,
                now_ms,
                enabled: connection == ConnectionState::Connected,
                alpha: 1.0,
                anchor: egui::Pos2::ZERO,
                angle: 0.0,
                mirrored: false,
                selected: ui.panel.as_ref().map(|p| &p.object),
                status_tint: ui.alerts.show != crate::alerts_ui::AlertShow::None,
                memory: overlay_memory,
                commands: overlay_cmds,
                open_panel: &mut *overlay_open,
                open_dashboard: &mut *overlay_dashboard,
                open_card: &mut ui.info_card,
                unix_ms,
                artwork,
                clip: overlay_clip,
            };
            draw_overlays(root.ctx(), set, &mut octx);
        }

        // the safe area first: the chrome sits inside it (D23)
        let ins = ui.insets;
        crate::ds::layout::set_safe_insets(root.ctx(), [ins.top, ins.right, ins.bottom, ins.left]);
        let edge = egui::Frame::NONE.fill(tk.bg);
        if ins.top > 0.0 {
            egui::Panel::top("safe-top")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.top)
                .show(root, |_| {});
        }
        if ins.bottom > 0.0 {
            egui::Panel::bottom("safe-bottom")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.bottom)
                .show(root, |_| {});
        }
        if ins.left > 0.0 {
            egui::Panel::left("safe-left")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.left)
                .show(root, |_| {});
        }
        if ins.right > 0.0 {
            egui::Panel::right("safe-right")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.right)
                .show(root, |_| {});
        }
        // Shell navigation chrome: left rail (Desktop/Compact) or bottom tab bar (Phone) + top header (P8.3.1)
        ui.nav_rects.clear();
        ui.rail_rect = None;
        ui.tab_bar_rect = None;
        ui.header_rect = None;
        let (conn_col, conn_tip) = match connection {
            ConnectionState::Connected => (tk.ok, ui.i18n.t("nav-conn-connected")),
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => {
                (tk.warn, ui.i18n.t("conn-connecting"))
            }
            ConnectionState::AuthFailed => (tk.alert, ui.i18n.t("conn-auth-failed")),
            ConnectionState::CertificateChanged => (tk.alert, ui.i18n.t("conn-cert-changed")),
            ConnectionState::Disconnected => (tk.alert, ui.i18n.t("conn-disconnected")),
        };
        let l_3d = ui.i18n.t("nav-3d");
        let l_dash = ui.i18n.t("nav-dashboard");
        let l_list = ui.i18n.t("nav-list");
        let l_editor = ui.i18n.t("nav-editor");
        let l_theme = ui.i18n.t("nav-theme");
        let l_settings = ui.i18n.t("nav-settings");
        let active_nav = ui.page.nav_target();
        let mut clicked_nav = None;
        let header_h = if bp == crate::ds::layout::Breakpoint::Desktop {
            crate::ds::nav::Header::HEIGHT_DESKTOP
        } else {
            crate::ds::nav::Header::HEIGHT_COMPACT
        };
        if bp == crate::ds::layout::Breakpoint::Phone {
            let tab_items = [
                crate::ds::nav::NavItem {
                    id: NavTarget::Scene3d,
                    icon: crate::ds::icon::Icon::Box,
                    label: l_3d.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Dashboard,
                    icon: crate::ds::icon::Icon::LayoutGrid,
                    label: l_dash.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::List,
                    icon: crate::ds::icon::Icon::List,
                    label: l_list.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Settings,
                    icon: crate::ds::icon::Icon::SlidersHorizontal,
                    label: l_settings.as_ref(),
                },
            ];
            egui::Panel::bottom("fl-tab-bar")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(crate::ds::nav::TabBar::<NavTarget>::HEIGHT)
                .show(root, |area| {
                    let r = area.max_rect();
                    ui.tab_bar_rect = Some(r);
                    clicked_nav = crate::ds::nav::TabBar::new(&tab_items, Some(active_nav))
                        .show_with_rects(area, r, &mut ui.nav_rects);
                });
        }

        // Top header bar (P8.3.1, P8.3.3)
        let device_settings_stub = crate::app::settings::DeviceSettings {
            device_name: ui.device_name_setting.clone(),
            ..Default::default()
        };
        let device_name = crate::app::settings::effective_device_name(
            &device_settings_stub,
            &ui.process,
            &app.replica,
        );
        let initials = crate::app::settings::initials(device_name);
        let proc_role = ui.i18n.t(ui.process.role.key());
        let role_line = match app.replica.role() {
            Some(floorlight_protocol::Role::Admin) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-admin"))
            }
            Some(floorlight_protocol::Role::Controller) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-controller"))
            }
            Some(floorlight_protocol::Role::Viewer) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-viewer"))
            }
            None => proc_role.into_owned(),
        };
        let version_mismatch = app.replica.hub_version().and_then(|hub_v| {
            (hub_v != ui.process.version).then(|| {
                let mut args = crate::FluentArgs::new();
                args.set("hub", hub_v.to_owned());
                args.set("client", ui.process.version.to_owned());
                ui.i18n
                    .t_args("nav-version-mismatch", Some(&args))
                    .into_owned()
            })
        });
        let house_label = if house.name.trim().is_empty() {
            "floorlight"
        } else {
            house.name.as_str()
        };
        let page_label = ui.i18n.t(ui.page.label_key());
        let search_hint = ui.i18n.t("nav-search-hint");
        let ha_label = ui.i18n.t("nav-ha-label");
        let shortcut = if cfg!(target_os = "macos") {
            "Cmd K"
        } else {
            "Ctrl K"
        };
        let mut header_out = crate::ds::nav::HeaderOut::default();
        egui::Panel::top("fl-header")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .resizable(false)
            .exact_size(header_h)
            .show(root, |area| {
                let r = area.max_rect();
                ui.header_rect = Some(r);
                header_out = crate::ds::nav::Header {
                    house: house_label,
                    page: page_label.as_ref(),
                    search_hint: search_hint.as_ref(),
                    shortcut,
                    ha_label: ha_label.as_ref(),
                    ha_status: conn_col,
                    notices: crate::alerts_ui::badge_count(app.replica.alerts(), &ui.alerts),
                    initials: &initials,
                    device: device_name,
                    role: &role_line,
                    version_mismatch: version_mismatch.as_deref(),
                    traffic_lights: ui.window_chrome.traffic_lights,
                }
                .show(area, r);
            });
        ui.header_out = header_out;
        // the navigation tabs under the header (design system v2: they replace the rail)
        if bp != crate::ds::layout::Breakpoint::Phone {
            let mut tab_items = vec![
                crate::ds::nav::NavItem {
                    id: NavTarget::Scene3d,
                    icon: crate::ds::icon::Icon::Box,
                    label: l_3d.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Dashboard,
                    icon: crate::ds::icon::Icon::LayoutGrid,
                    label: l_dash.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::List,
                    icon: crate::ds::icon::Icon::List,
                    label: l_list.as_ref(),
                },
            ];
            if show_editor {
                tab_items.push(crate::ds::nav::NavItem {
                    id: NavTarget::Editor,
                    icon: crate::ds::icon::Icon::PencilRuler,
                    label: l_editor.as_ref(),
                });
            }
            tab_items.push(crate::ds::nav::NavItem {
                id: NavTarget::Settings,
                icon: crate::ds::icon::Icon::SlidersHorizontal,
                label: l_settings.as_ref(),
            });
            let actions = [crate::ds::nav::NavItem {
                id: NavTarget::Theme,
                icon: crate::ds::icon::Icon::Sun,
                label: l_theme.as_ref(),
            }];
            egui::Panel::top("fl-nav-tabs")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(crate::ds::nav::NavTabs::<NavTarget>::HEIGHT)
                .show(root, |area| {
                    let r = area.max_rect();
                    ui.rail_rect = None;
                    let left = tk.page_margin(r.width());
                    if let Some(c) =
                        crate::ds::nav::NavTabs::new(&tab_items, &actions, Some(active_nav))
                            .left(left)
                            .show(area, r, &mut ui.nav_rects)
                    {
                        clicked_nav = Some(c);
                    }
                });
            // the header grows by the tab row: the stage starts below both
            if let Some(h) = ui.header_rect.as_mut() {
                h.max.y += crate::ds::nav::NavTabs::<NavTarget>::HEIGHT;
            }
        }
        if header_out.ha_rect.is_positive() {
            ui.nav_rects
                .push((NavTarget::Connection, header_out.ha_rect));
        }
        match clicked_nav {
            Some(NavTarget::Scene3d) => ui.page_request = Some(Page::Scene3d),
            Some(NavTarget::Dashboard) => ui.page_request = Some(Page::Dashboard),
            Some(NavTarget::List) => ui.page_request = Some(Page::List),
            Some(NavTarget::Editor) => ui.page_request = Some(Page::Editor),
            Some(NavTarget::Settings) => {
                // the tab bar opens the phone's list of tabs (P8.8.1)
                ui.settings.phone_list = true;
                ui.page_request = Some(Page::Settings(ui.settings.tab));
            }
            Some(NavTarget::Theme) => ui.theme_popover_open = !ui.theme_popover_open,
            Some(NavTarget::Connection) => ui.conn_popover_open = !ui.conn_popover_open,
            None => {}
        }
        // the command palette (P8.5.3): the header's search field opens it too
        if header_out.search && !ui.palette.open {
            ui.palette.open();
        }
        if ui.palette.open {
            ui.search
                .ensure(house_rev, house, &ui.hidden, &app.replica, &ui.i18n, admin);
            if let Some(i) =
                crate::ds::nav::palette::show(root.ctx(), &mut ui.palette, &ui.search, &ui.i18n)
            {
                ui.palette_pick = ui.search.item(i).map(|it| it.target.clone());
            }
        }
        // the bell and its list (P8.5.2)
        ui.alerts.prune(app.replica.alerts());
        ui.bell_rect =
            (header_out.bell_rect != egui::Rect::NOTHING).then_some(header_out.bell_rect);
        if header_out.bell {
            ui.alerts.open = !ui.alerts.open;
        }
        if ui.alerts.open
            && let Some(anchor) = ui.bell_rect
            && let Some(a) = crate::alerts_ui::show(
                &mut ui.alerts,
                root.ctx(),
                anchor,
                &app.replica,
                &ui.i18n,
                unix_ms,
            )
        {
            ui.alert_action = Some(a);
        }
        if header_out.house && admin {
            ui.house_popover_open = !ui.house_popover_open;
            if ui.house_popover_open && app.hub_settings().is_none() {
                ui.hub_settings_action =
                    Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
            }
        }
        // the HA chip opens the connection popover: state, HA settings, pair a device
        if header_out.ha {
            ui.conn_popover_open = !ui.conn_popover_open;
        }
        let _ = (conn_tip.as_ref(), l_theme.as_ref());
        // Theme popover anchored to the rail's Theme button (P8.3.1)
        if let Some(theme_anchor) = ui.nav_rect(NavTarget::Theme) {
            let t_title = ui.i18n.t("nav-theme");
            let t_dark = ui.i18n.t("nav-theme-dark");
            let t_light = ui.i18n.t("nav-theme-light");
            let t_all = ui.i18n.t("nav-theme-all");
            let t_locked = ui.i18n.t("theme-locked");
            let locked = |k| {
                app.replica.profile().is_some_and(|(_, v)| {
                    v.is_locked(floorlight_protocol::FieldKey::ThemeMode) || v.is_locked(k)
                })
            };
            // every theme the hub knows, with its colours (themes v3); the built-ins offline
            let pals = app
                .replica
                .theme()
                .map_or(&ui.builtin_palettes[..], |t| &t.palettes[..]);
            let pout = crate::ds::nav::ThemePopover {
                anchor: theme_anchor,
                palettes: pals,
                active_name: ui.active_theme_name.as_deref(),
                title: t_title.as_ref(),
                dark_label: t_dark.as_ref(),
                light_label: t_light.as_ref(),
                all_themes_label: admin.then_some(t_all.as_ref()),
                locked_dark: locked(floorlight_protocol::FieldKey::ThemeDark),
                locked_light: locked(floorlight_protocol::FieldKey::ThemeLight),
                locked_hint: t_locked.as_ref(),
            }
            .show(
                root.ctx(),
                &mut ui.theme_popover_open,
                &mut ui.theme_popover_rects,
            );
            if let Some(name) = pout.picked {
                ui.theme_pick_request = Some(name);
            }
            if pout.open_hub_settings {
                ui.page_request = Some(Page::Settings(crate::panels::settings::Tab::Hub));
            }
        }
        // The connection dot's popover: the state and, for admins, "Pair a device" (P8.12.3)
        if ui.conn_popover_open
            && let Some(anchor) = ui.nav_rect(NavTarget::Connection)
        {
            let mut pair = false;
            let mut open_ha = false;
            crate::ds::surfaces::Popover::new("rail-connection", anchor)
                .width(220.0)
                .show(root.ctx(), &mut ui.conn_popover_open, |area| {
                    area.horizontal(|area| {
                        let (r, _) =
                            area.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                        crate::ds::surfaces::StatusDot::paint(
                            area.painter(),
                            r.center(),
                            8.0,
                            conn_col,
                        );
                        area.label(crate::ds::text::small(conn_tip.as_ref(), &tk).color(tk.text));
                    });
                    area.add_space(tk.space[2]);
                    open_ha = crate::ds::widgets::Button::new(&ui.i18n.t("nav-ha-label"))
                        .kind(crate::ds::widgets::ButtonKind::Secondary)
                        .size(crate::ds::widgets::ButtonSize::S)
                        .icon(crate::ds::icon::Icon::SlidersHorizontal)
                        .show(area)
                        .clicked();
                    if admin {
                        area.add_space(tk.space[1]);
                        pair = crate::ds::widgets::Button::new(&ui.i18n.t("devices-pair"))
                            .kind(crate::ds::widgets::ButtonKind::Secondary)
                            .size(crate::ds::widgets::ButtonSize::S)
                            .icon(crate::ds::icon::Icon::Smartphone)
                            .show(area)
                            .clicked();
                    }
                });
            if pair {
                ui.conn_popover_open = false;
                ui.page_request = Some(Page::Settings(crate::panels::settings::Tab::Devices));
            }
            if open_ha {
                ui.conn_popover_open = false;
                ui.page_request = Some(Page::Settings(if admin {
                    crate::panels::settings::Tab::HomeAssistant
                } else {
                    crate::panels::settings::Tab::Device
                }));
            }
        }
        // House picker popover in the header breadcrumb (P7.6.3 / P8.3.1, admin only)
        if ui.house_popover_open && admin {
            let mut close_house = false;
            crate::ds::surfaces::Popover::new("header-house-picker", header_out.house_rect)
                .width(220.0)
                .show(root.ctx(), &mut ui.house_popover_open, |area| {
                    if let Some(hs) = app.hub_settings()
                        && !hs.houses.is_empty()
                    {
                        for stem in &hs.houses {
                            let active = hs.house.as_deref() == Some(stem.as_ref());
                            let resp = crate::ds::widgets::MenuItem::new(stem.as_ref())
                                .selected(active)
                                .show(area);
                            if resp.clicked() {
                                if !active {
                                    ui.hub_settings_action = Some(
                                        crate::panels::hub_settings::HubSettingsAction::SelectHouse(
                                            stem.to_string(),
                                        ),
                                    );
                                }
                                close_house = true;
                            }
                        }
                    } else {
                        area.label(crate::ds::text::small(house_label, &tk));
                    }
                });
            if close_house {
                ui.house_popover_open = false;
            }
        }

        // the stage: right of the rail, between the header and the phone tab bar
        let mut stage = root.ctx().content_rect();
        if let Some(r) = ui.rail_rect {
            stage.min.x = stage.min.x.max(r.max.x);
        }
        if let Some(r) = ui.header_rect {
            stage.min.y = stage.min.y.max(r.max.y);
        }
        if let Some(r) = ui.tab_bar_rect {
            stage.max.y = stage.max.y.min(r.min.y);
        }
        // the host's setup screen is about connecting: no "connecting" banner over it
        if !ui.host_setup
            && let Some(tab) =
                crate::hud::connection_banner_in(root.ctx(), stage, &ui.i18n, connection, admin)
        {
            ui.page_request = Some(Page::Settings(tab));
        }
        host.host_ui(root.ctx(), &ui.i18n);
        // panels first: the free rect (pointer routing, chrome) must exclude them, or a
        // drag on a panel's slider orbits the camera (P5.F.4)
        // a station has no single entity: its own panel (P4.3.1)
        ui.panel_rect = None;
        ui.panel_next_rect = None;
        ui.open_camera = None;
        if ui.page == Page::Scene3d {
            let station = ui.panel.as_ref().and_then(|p| {
                house.floors.iter().enumerate().find_map(|(fi, f)| {
                    f.objects
                        .iter()
                        .find(|o| o.id == p.object)
                        .and_then(|o| o.station.as_ref().map(|b| (fi, o, b)))
                })
            });
            if let (Some((fi, o, b)), Some(panel)) = (station, ui.panel.as_mut()) {
                // the station in the panel frame (P8.4.4): KPI tiles and the profile
                let profiles = crate::profiles::ProfileRegistry::builtin();
                let size = root.max_rect().size();
                let mut info = crate::panel::PanelInfo {
                    icon: Some(crate::ds::icon::Icon::Activity),
                    sub: floorlight_house::rooms::room_at(
                        &house.floors[fi],
                        glam::Vec2::new(o.pos.0, o.pos.1),
                    )
                    .map(|r| r.name.clone())
                    .unwrap_or_default(),
                    top: ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0),
                    ..Default::default()
                };
                if let Some(p) = profiles.resolve(b) {
                    info.chips.push(p.id().to_owned());
                }
                let title = ui.i18n.t("station-panel-title").into_owned();
                let (i18n, replica) = (&ui.i18n, &app.replica);
                let out = panel.show_custom(
                    root,
                    PanelLayout::for_size(size.x, size.y),
                    &title,
                    &info,
                    i18n,
                    &mut |ui| {
                        crate::overlay::station::station_body(ui, i18n, replica, b, &profiles)
                    },
                );
                ui.panel_rect = Some(out.rect);
                if out.close {
                    ui.panel = None;
                }
            } else if let Some(panel) = &mut ui.panel {
                let size = root.max_rect().size();
                let remote = house
                    .floors
                    .iter()
                    .flat_map(|f| &f.objects)
                    .find(|o| o.id == panel.object)
                    .and_then(|o| o.remote.as_ref())
                    .map(floorlight_house::Entity::to_ref);
                let target = app
                    .panel_target(&panel.object)
                    .map(|(id, state, kind)| PanelTarget {
                        id,
                        state,
                        kind,
                        artwork: match kind.id() {
                            "media" => artwork.lookup(&app.replica, id),
                            "camera" => ui.cameras.picture(id).map(|p| p.0),
                            _ => None,
                        },
                        replica: Some(&app.replica),
                        object_remote: remote.as_ref(),
                        camera: (kind.id() == "camera").then(|| {
                            let pic = ui.cameras.picture(id);
                            crate::devices::CameraInfo {
                                size: pic.map_or(egui::vec2(16.0, 9.0), |p| p.1),
                                taken_unix_ms: pic.map_or(0, |p| p.2),
                                unavailable: ui.cameras.unavailable(id),
                                now_unix_ms: unix_ms,
                            }
                        }),
                    });
                ui.open_camera = target
                    .as_ref()
                    .filter(|t| t.kind.id() == "camera")
                    .map(|t| t.id.clone());
                panel.missing = target
                    .is_none()
                    .then(|| {
                        house
                            .floors
                            .iter()
                            .flat_map(|f| &f.objects)
                            .find(|o| o.id == panel.object)
                            .and_then(|o| o.entity.as_ref())
                            .map(|e| e.0.to_string())
                    })
                    .flatten();
                let mut info = panel_info(app, house, &panel.object, &ui.i18n, unix_ms);
                info.top = ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0);
                let out = panel.show(
                    root,
                    PanelLayout::for_size(size.x, size.y),
                    target,
                    &info,
                    &ui.i18n,
                    now_ms,
                    // a viewer sees the controls disabled (review M6)
                    connection == ConnectionState::Connected && app.can_command(),
                );
                ui.panel_rect = Some(out.rect);
                ui.panel_next_rect = out.next_rect;
                panel_out = Some(out);
            } else if let Some(sheet) = &mut ui.room {
                // the room sheet (1.3 room control) in the panel frame
                match crate::features::room::RoomVm::build(
                    house,
                    sheet.floor,
                    &sheet.room,
                    &app.replica,
                ) {
                    Some(vm) => {
                        let size = root.max_rect().size();
                        let info = crate::panel::PanelInfo {
                            icon: Some(crate::ds::icon::Icon::House),
                            sub: ui.i18n.t("room-sheet-sub").into_owned(),
                            top: ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0),
                            ..Default::default()
                        };
                        let enabled = connection == ConnectionState::Connected && app.can_command();
                        let (i18n, replica, memory) = (&ui.i18n, &app.replica, &mut sheet.memory);
                        let mut commands = Vec::new();
                        let mut out = sheet.panel.show_custom(
                            root,
                            PanelLayout::for_size(size.x, size.y),
                            &vm.name,
                            &info,
                            i18n,
                            &mut |ui| {
                                commands = crate::features::room_view::room_controls(
                                    ui, &vm, replica, memory, i18n, now_ms, enabled,
                                );
                            },
                        );
                        ui.panel_rect = Some(out.rect);
                        if out.close {
                            ui.room = None;
                        }
                        out.commands = commands;
                        out.close = false;
                        panel_out = Some(out);
                    }
                    // the room is gone (house edited): close the sheet
                    None => ui.room = None,
                }
            }
        }
        // the model centres in the stage beside the docked panel (design §5.2)
        let screen = root.ctx().content_rect();
        let stage_mapping = if ui.page == Page::Scene3d {
            // short screens: between the title block and the bottom pills (preview 6)
            let short = (!crate::scene_chrome::shows_display_title(screen.size())).then(|| {
                let top = ui
                    .scene_chrome
                    .title_rect
                    .map_or(screen.min.y + 120.0, |r| r.max.y + 8.0);
                let left = ui.rail_rect.map_or(screen.min.x, |r| r.max.x);
                egui::Rect::from_min_max(
                    egui::pos2(left, top),
                    egui::pos2(screen.max.x, screen.max.y - 72.0),
                )
            });
            stage_map(screen, ui.panel_rect, short)
        } else {
            [0.0, 0.0, 1.0]
        };
        ui.stage = stage_mapping;
        if stage_mapping
            .iter()
            .zip(app.camera.stage_target())
            .any(|(a, b)| (a - b).abs() > 1e-4)
        {
            root.ctx().request_repaint();
        }
        // the floating info card, left of the tool column (P8.4.4)
        ui.info_card_rect = None;
        if ui.page == Page::Scene3d
            && let Some(target) = ui.info_card.clone()
        {
            match crate::info_card::card_model(&target, &app.replica, house, &ui.i18n, unix_ms) {
                Some(card) => {
                    let screen = root.ctx().content_rect();
                    let top_right = ui
                        .scene_chrome
                        .tool_rect(crate::scene_chrome::SceneTool::ZoomIn)
                        .map_or(egui::pos2(screen.max.x - 72.0, screen.min.y + 72.0), |r| {
                            egui::pos2(r.min.x - 16.0, r.min.y)
                        });
                    let out = crate::info_card::show(root.ctx(), top_right, &card, &ui.i18n);
                    ui.info_card_rect = out.rect;
                    match out.action {
                        Some(crate::info_card::CardAction::OpenDashboard(id)) => {
                            *overlay_dashboard = Some(id);
                            ui.info_card = None;
                        }
                        Some(crate::info_card::CardAction::OpenPanel(o)) => {
                            *overlay_open = Some(o);
                        }
                        None => {}
                    }
                    if out.close {
                        ui.info_card = None;
                    }
                }
                None => ui.info_card = None,
            }
        }
        // the on-screen keyboard is a panel too (P6.3.1)
        let want_osk = crate::osk::Osk::wanted(
            ui.osk_mode,
            ui.kiosk,
            ui.touch_editor,
            ui.last_touch,
            ui.osk.target().is_some(),
        );
        ui.osk.show(root, &ui.i18n, want_osk);
        // the object list sidebar (kept for editor P7.6.4 and legacy side-panel callers;
        // full page lives on Page::List)
        let full_editor = editor
            .as_ref()
            .is_some_and(|e| e.scope == EditorScope::Full);
        let assign_to = editor
            .as_ref()
            .filter(|_| full_editor)
            .and_then(|e| e.selected_object(house))
            .map(|o| (o.id.as_str(), &o.kind));
        if matches!(ui.page, Page::Scene3d | Page::Editor)
            && (editor.is_none() || full_editor)
            && let Some(a) = ui.objects.show(
                root,
                &ui.i18n,
                // the editor works on everything; the viewer hides (P10.6.3)
                if editor.is_none() {
                    ui.shown_house.as_ref().unwrap_or(house)
                } else {
                    house
                },
                &app.replica,
                crate::lists::DeviceSource {
                    entities: app.entities().map(|(_, l)| l),
                    refused: app.entities_refused(),
                    assign_to,
                    hidden: if editor.is_none() {
                        Some(&ui.hidden)
                    } else {
                        None
                    },
                },
            )
        {
            ui.list_action = Some(a);
        }
        // a bottom sheet covers the stage's lower part: the chrome stays above it (P8.4.1)
        let mut free_now = root.available_rect_before_wrap();
        if let Some(r) = ui.panel_rect
            && r.max.y >= free_now.max.y - 0.5
            && r.width() >= free_now.width() - 0.5
        {
            free_now.max.y = free_now.max.y.min(r.min.y).max(free_now.min.y);
        }
        ui.egui_free_rect = Some(free_now);
        ui.chrome.begin(free_now);
        let build_settings_view = || match (ui.process.role, app.replica.hub_link()) {
            (crate::app::settings::ProcessRole::Client, Some(ConnectionState::Connected))
            | (crate::app::settings::ProcessRole::Web, _) => {
                crate::panels::settings::HubStatus::Reachable {
                    version: app.replica.hub_version().map(Into::into),
                }
            }
            (crate::app::settings::ProcessRole::Client, Some(s)) => {
                crate::panels::settings::HubStatus::Unreachable(s)
            }
            (crate::app::settings::ProcessRole::Client, None) => {
                crate::panels::settings::HubStatus::Unreachable(ConnectionState::Connecting)
            }
            _ => crate::panels::settings::HubStatus::NotAClient,
        };
        if let Some(e) = editor.as_mut() {
            let vp = root.max_rect().size();
            // the editor shell (P8.7.1): context bar, inspector, tool rail
            // the touch editor and its PIN are native only (plan, Task 3.3.1)
            let clicks = crate::editor::chrome::context_bar(
                root,
                &mut ui.editor_chrome,
                &ui.i18n,
                e,
                house,
                !cfg!(target_arch = "wasm32"),
            );
            crate::editor::chrome::inspector(
                root,
                &mut ui.editor_chrome,
                &ui.i18n,
                e,
                house,
                app.replica.dashboards(),
                bp,
            );
            let stage = root.available_rect_before_wrap();
            ui.egui_free_rect = Some(stage);
            crate::editor::chrome::tool_rail(root.ctx(), &mut ui.editor_chrome, &ui.i18n, e, stage);
            crate::editor::chrome::keys_hint(root.ctx(), &ui.i18n, stage);
            if e.needs_fit {
                // free stage: right of the tool rail, left of the inspector
                let free = egui::Rect::from_min_max(
                    egui::pos2(stage.min.x + 80.0, stage.min.y + 16.0),
                    egui::pos2(stage.max.x - 16.0, stage.max.y - 32.0),
                );
                e.fit_to_stage(house, free, Vec2::new(vp.x, vp.y));
            }
            let plan_clip = stage;
            ui.import_request |= clicks.import;
            if clicks.undo || clicks.redo {
                ui.editor_undo = Some(clicks.redo);
            }
            ui.editor_save |= clicks.save;
            if let Some(i) = clicks.floor {
                ui.floor_request = Some(Some(i));
            }
            if clicks.dashboards {
                ui.dashboard_setup_action = Some(ui.dashboard_setup.open(app.replica.dashboards()));
            }
            if clicks.touch_pin {
                ui.pin_setup = Some(String::new());
            }
            if clicks.list {
                ui.objects.open = !ui.objects.open;
            }
            if clicks.save_view {
                ui.view_save = Some((String::new(), false));
            }
            if let Some((name, home)) = &mut ui.view_save {
                let mut done = false;
                let mut cancel = false;
                let title = ui.i18n.t("views-save");
                crate::ds::surfaces::Dialog::new("view-save", &title)
                    .width(300.0)
                    .show(root.ctx(), |w| {
                        use crate::ds::widgets::{Button, ButtonKind, Checkbox, TextField};
                        TextField::new(name).show(w);
                        Checkbox::new(home, &ui.i18n.t("views-home")).show(w);
                        w.horizontal(|w| {
                            done = Button::new(&ui.i18n.t("editor-ok"))
                                .kind(ButtonKind::Primary)
                                .show(w)
                                .clicked()
                                && !name.trim().is_empty();
                            cancel = Button::new(&ui.i18n.t("editor-cancel"))
                                .kind(ButtonKind::Ghost)
                                .show(w)
                                .clicked();
                        });
                    });
                if done {
                    ui.view_save_done = ui.view_save.take();
                } else if cancel {
                    ui.view_save = None;
                }
            }
            e.show_room_prompt(root.ctx(), &ui.i18n);
            e.show_station_form(root.ctx(), &ui.i18n, app.entities(), Some(&app.replica));
            e.show_floors(root.ctx(), &ui.i18n, house);
            e.show_wall_view(root.ctx(), &ui.i18n, house);
            e.show_triggers(root.ctx(), &ui.i18n, house, app.entities().map(|(_, l)| l));
            e.show_picker(
                root.ctx(),
                &ui.i18n,
                app.entities(),
                app.entities_refused(),
                Some(&app.replica),
            );
            if e.view == EditorView::Plan {
                e.draw_plan(root, house, Vec2::new(vp.x, vp.y), background, plan_clip);
            }
        } else {
            match ui.page {
                Page::Dashboard => {
                    ui.egui_free_rect = None;
                    let now_unix_s = (unix_ms > 0).then_some((unix_ms / 1_000) as i64);
                    ui.dashboard
                        .show_page(root, &ui.i18n, &app.replica, now_unix_s, admin);
                    // "Thresholds" opens the dashboard setup (P8.6.2)
                    if std::mem::take(&mut ui.dashboard.setup_request) {
                        ui.settings_action =
                            Some(crate::panels::settings::SettingsAction::Dashboards);
                    }
                }
                Page::List => {
                    ui.egui_free_rect = None;
                    if let Some(a) = ui.objects.show_page(
                        root,
                        &ui.i18n,
                        ui.shown_house.as_ref().unwrap_or(house),
                        &app.replica,
                        crate::lists::DeviceSource {
                            entities: app.entities().map(|(_, l)| l),
                            refused: app.entities_refused(),
                            assign_to: None,
                            hidden: Some(&ui.hidden),
                        },
                    ) {
                        ui.list_action = Some(a);
                    }
                }
                Page::Settings(_) => {
                    ui.egui_free_rect = None;
                    let hub_status = build_settings_view();
                    let views: Vec<String> = house.views.iter().map(|v| v.name.clone()).collect();
                    let rooms = crate::panels::settings::room_choices(house);
                    let floors = crate::panels::settings::floor_choices(house);
                    let players = crate::media_bar::players(&app.replica);
                    let quick = crate::quick_bar::candidates(&app.replica);
                    let tts = crate::panels::hub_settings::tts_engines(&app.replica);
                    let view = crate::panels::settings::SettingsView {
                        players: &players,
                        quick: &quick,
                        tts: &tts,
                        profiles: app.profiles(),
                        me: app.replica.profile().and_then(|(k, _)| k.copied()),
                        other: app.other_profile(),
                        announce_test: app.announce_test(),
                        info: &ui.process,
                        kiosk: ui.kiosk,
                        admin,
                        control: app
                            .replica
                            .role()
                            .is_some_and(|r| r >= floorlight_protocol::Role::Controller),
                        hub: ui.hub,
                        hub_settings: app.hub_settings(),
                        hub_status,
                        themes: app.replica.theme().map_or(&[][..], |t| &t.palettes[..]),
                        devices: app.devices(),
                        pair_code: app.pair_code(),
                        theme_result: app.theme_imported(),
                        backups: app.backups(),
                        ha_login: app.ha_login(),
                        ha_login_wrong_code: app.ha_login_wrong_code(),
                        bundle_preview: app.bundle_preview(),
                        bundle_result: app.bundle_result(),
                        restore_error: app.restore_error(),
                        house_error: app.house_error(),
                        secure: app.hub_settings().is_some_and(|h| h.credentials_allowed),
                        views: &views,
                        rooms: &rooms,
                        floors: &floors,
                        unix_ms,
                        ha_connection: app.replica.connection(),
                        ha_info: app.replica.ha_info().map(|h| (&*h.version, h.entity_count)),
                        palettes: &ui.builtin_palettes,
                        profile: app.replica.profile().map(|(_, v)| v),
                    };
                    ui.settings.prompt_open = ui.leave_prompt.is_some();
                    if let Some(a) = ui.settings.show_page(root, &ui.i18n, view) {
                        ui.settings_action = Some(a);
                    }
                    if let Some(tab) = ui.settings.leave_request.take() {
                        ui.leave_prompt = Some(LeaveTarget::Page(Page::Settings(tab)));
                    }
                    ui.set_page(Page::Settings(ui.settings.tab));
                }
                Page::Scene3d | Page::Editor => {
                    // no house and no Home Assistant: the welcome card (P8.6.5); connected
                    // admin with no house yet: draw or import (P8.R.4)
                    if ui.page == Page::Scene3d
                        && editor.is_none()
                        && !ui.host_setup
                        && let Some(mode) = crate::first_run::first_run(house, &app.replica)
                        && let Some(p) = crate::first_run::show(root.ctx(), stage, &ui.i18n, mode)
                    {
                        use crate::first_run::FirstRunPick;
                        match p {
                            FirstRunPick::Hub => {
                                ui.page_request =
                                    Some(Page::Settings(crate::panels::settings::Tab::Device));
                            }
                            FirstRunPick::HomeAssistant => {
                                ui.page_request = Some(Page::Settings(if admin {
                                    crate::panels::settings::Tab::HomeAssistant
                                } else {
                                    crate::panels::settings::Tab::Device
                                }));
                            }
                            FirstRunPick::Import => ui.import_request = true,
                            FirstRunPick::Draw => ui.page_request = Some(Page::Editor),
                        }
                    }
                    let free = ui.chrome.free();
                    let chrome_out = crate::scene_chrome::show(
                        root.ctx(),
                        &mut ui.scene_chrome,
                        crate::scene_chrome::SceneChromeCtx {
                            free,
                            stage,
                            house,
                            hidden: &ui.hidden,
                            replica: &app.replica,
                            i18n: &ui.i18n,
                            active_floor: app.active_floor(),
                            connection,
                            sun: app.replica.sun(),
                            allow_import: viewer_import_allowed(ui.touch_editor),
                            alerts: {
                                let (all, warn) =
                                    crate::alerts_ui::counts(app.replica.alerts(), &ui.alerts);
                                (
                                    all,
                                    warn,
                                    crate::alerts_ui::worst_color(
                                        app.replica.alerts(),
                                        &ui.alerts,
                                        &tk,
                                    ),
                                )
                            },
                            heat: prefs.heatmap.map(|value| crate::heat::MiniScale {
                                value,
                                rooms: heat_rooms,
                                sources: heat_sources,
                            }),
                            kiosk: ui.kiosk,
                            media_show: ui.media_bar.settings.show,
                            heat_extra: heat_entries,
                            heat_extra_on: ui.heat_extra.as_ref(),
                        },
                        &mut ui.wall_mode,
                        &mut ui.exploded,
                        prefs,
                    );
                    if let Some(on) = chrome_out.media_show {
                        ui.media_show_request = Some(on);
                    }
                    if let Some(src) = chrome_out.heat_extra {
                        ui.heat_extra = src;
                        ui.heat_extra_changed = true;
                    }
                    if let Some(cam) = chrome_out.camera {
                        ui.camera_action = Some(cam);
                    }
                    if let Some(choice) = chrome_out.floor {
                        ui.floor_request = Some(choice);
                    }
                    ui.view_choice = chrome_out.view;
                    if chrome_out.import {
                        ui.import_request = true;
                    }
                    // the media pill at the bottom centre (P8.11.1, ADR 0047); a bottom sheet
                    // (phone, compact) owns the bottom while it is open
                    let sheet_open = (ui.panel.is_some() || ui.info_card.is_some())
                        && bp != crate::ds::layout::Breakpoint::Desktop;
                    if editor.is_none() && !sheet_open {
                        let art = ui
                            .media_bar
                            .shown
                            .as_ref()
                            .and_then(|id| artwork.lookup(&app.replica, id));
                        overlay_cmds.extend(crate::media_bar::show(
                            root.ctx(),
                            &mut ui.media_bar,
                            crate::media_bar::PillCtx {
                                replica: &app.replica,
                                house,
                                i18n: &ui.i18n,
                                free,
                                artwork: art,
                                now_s: unix_ms as f64 / 1000.0,
                                now_ms,
                                dimmed: ui.dim_alpha > 0.0,
                                beside: crate::quick_bar::wanted_width(
                                    root.ctx(),
                                    &ui.quick_bar,
                                    &app.replica,
                                )
                                .unwrap_or(0.0),
                                commands: app.can_command(),
                            },
                        ));
                        overlay_cmds.extend(crate::quick_bar::show(
                            root.ctx(),
                            &mut ui.quick_bar,
                            crate::quick_bar::QuickCtx {
                                replica: &app.replica,
                                free,
                                media: ui.media_bar.rect,
                                now_ms,
                                commands: app.can_command(),
                            },
                        ));
                    } else {
                        ui.media_bar.rect = None;
                        ui.quick_bar.rect = None;
                    }
                    // the bottom bar is gone (P8.9.4): HUD, heat legend and the touch edit
                    // button stack from the stage's bottom left
                    ui.chrome.begin(free);
                    // the hovered dot of the heatmap's mini scale outlines its room (D32)
                    if let Some((f, r)) = ui.scene_chrome.heat_hover
                        && let Some(lift) = app.floor_lift(f)
                    {
                        let vp = root.ctx().content_rect().size();
                        crate::heat::paint_room_outline(
                            root.ctx(),
                            house,
                            f,
                            r,
                            lift,
                            app.camera.view_proj(Vec2::new(vp.x, vp.y)),
                            &tk,
                            free,
                        );
                    }
                    if let Some(t) = trigger_bar(root.ctx(), &mut ui.chrome, app, house) {
                        ui.trigger_request = Some(t);
                    }
                    if ui.touch_editor && ui.pin_entry.is_none() {
                        ui.touch_request =
                            crate::app::touch_ui::edit_button(root.ctx(), &mut ui.chrome, &ui.i18n);
                    }
                }
            }
        }
        // An admin asked this device to identify itself (P10.5.4)
        identify_overlay(root.ctx(), ui, now_ms);
        // The save-or-discard question when leaving a dirty settings form (P8.6.3, P10.5.1)
        if ui.leave_prompt.is_some() {
            let tab = ui.settings.dirty_tab().unwrap_or(ui.settings.tab);
            let page = ui.i18n.t(tab.key()).into_owned();
            let mut args = crate::FluentArgs::new();
            args.set("page", page);
            let title = ui.i18n.t("settings-leave-title");
            let body = ui.i18n.t_args("settings-leave-body", Some(&args));
            let cancel = ui.i18n.t("settings-cancel");
            let discard = ui.i18n.t("settings-discard");
            let save = ui.i18n.t("settings-save");
            let mut answer = None;
            crate::ds::surfaces::Dialog::new("settings-leave-prompt", &title)
                .width(380.0)
                .show(root.ctx(), |w| {
                    w.label(crate::ds::text::body(body.as_ref(), &tk).color(tk.dim));
                    w.add_space(tk.space[3]);
                    w.with_layout(egui::Layout::right_to_left(egui::Align::Center), |w| {
                        if crate::ds::widgets::Button::new(save.as_ref())
                            .icon(crate::ds::icon::Icon::Save)
                            .kind(crate::ds::widgets::ButtonKind::Primary)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Save);
                        }
                        if crate::ds::widgets::Button::new(discard.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Secondary)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Discard);
                        }
                        if crate::ds::widgets::Button::new(cancel.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Cancel);
                        }
                    });
                });
            if answer.is_some() {
                ui.leave_action = answer;
            }
        }
        // Unsaved editor changes prompt when navigating away from Page::Editor (P8.3.1, D9)
        if let Some(target) = ui.leave_editor_prompt {
            let mut cancel = false;
            let title = ui.i18n.t("editor-leave-title");
            let body = ui.i18n.t("editor-leave-body");
            let save_lbl = ui.i18n.t("editor-leave-save");
            let discard_lbl = ui.i18n.t("editor-leave-discard");
            let cancel_lbl = ui.i18n.t("editor-cancel");
            crate::ds::surfaces::Dialog::new("editor-leave-prompt", &title)
                .width(360.0)
                .show(root.ctx(), |w| {
                    w.label(crate::ds::text::body(body.as_ref(), &tk));
                    w.add_space(tk.space[2]);
                    w.horizontal(|w| {
                        if crate::ds::widgets::Button::new(save_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Primary)
                            .show(w)
                            .clicked()
                        {
                            ui.leave_editor_action = Some(LeaveEditorAction::SaveAndLeave(target));
                        }
                        if crate::ds::widgets::Button::new(discard_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Danger)
                            .show(w)
                            .clicked()
                        {
                            ui.leave_editor_action =
                                Some(LeaveEditorAction::DiscardAndLeave(target));
                        }
                        if crate::ds::widgets::Button::new(cancel_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .show(w)
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if cancel {
                ui.leave_editor_prompt = None;
            }
        }
        // from the editor bar or the settings' hub tab
        if let Some(a) = ui
            .dashboard_setup
            .show(root.ctx(), &ui.i18n, app.entities())
        {
            ui.dashboard_setup_action = Some(a);
        }
        if let Some(entry) = &mut ui.pin_entry {
            ui.touch_request = crate::app::touch_ui::pin_pad(root.ctx(), &ui.i18n, entry)
                .or(ui.touch_request.take());
        }
        if let Some(entry) = &mut ui.pin_setup {
            ui.touch_request = crate::app::touch_ui::pin_setup(root.ctx(), &ui.i18n, entry)
                .or(ui.touch_request.take());
        }
        // notices become toasts (design system v2, ADR 0061)
        if let Some((text, until)) = ui.notice_text.take() {
            ui.toasts
                .push(crate::ds::surfaces::BannerKind::Info, text, until);
        }
        if let Some((key, until)) = ui.notice.take() {
            let text = ui.i18n.t(key).into_owned();
            ui.toasts
                .push(crate::ds::surfaces::BannerKind::Info, text, until);
        }
        {
            let mut area = root.ctx().content_rect();
            if let Some(r) = ui.header_rect {
                area.min.y = area.min.y.max(r.max.y);
            }
            if let Some(r) = ui.tab_bar_rect {
                area.max.y = area.max.y.min(r.min.y);
            }
            area.max.y -= ui.insets.bottom;
            ui.toasts.show(root.ctx(), area, now_ms);
        }
        if let Some((at, value, kind)) = app.adjust_bubble() {
            crate::features::adjust_view::value_bubble(root.ctx(), at, value, kind, &ui.i18n);
        }
        if let Some((pos, until)) = ui.blocked_hint {
            if now_ms < until {
                let hint = ui.i18n.t("ha-disconnected-tooltip");
                egui::Area::new(egui::Id::unique("blocked-hint"))
                    .fixed_pos(egui::pos2(pos.x + 12.0, pos.y + 12.0))
                    .order(egui::Order::Tooltip)
                    .show(root.ctx(), |area| {
                        egui::Frame::popup(area.style()).show(area, |area| {
                            area.label(hint.as_ref());
                        });
                    });
                // one more frame to take it away again
                root.ctx()
                    .request_repaint_after(Duration::from_millis(until - now_ms));
            } else {
                ui.blocked_hint = None;
            }
        }
        if let Some(object) = ui.confirm.clone() {
            match app.panel_target(&object) {
                Some((id, state, kind)) => {
                    let mut args = crate::FluentArgs::new();
                    args.set("name", crate::panel::display_name(id, state).to_owned());
                    let action = kind
                        .tap_label(state)
                        .map_or_else(|| ui.i18n.t("tap-confirm-run"), |k| ui.i18n.t(k));
                    args.set("action", action.to_string());
                    let text = ui.i18n.t_args("tap-confirm", Some(&args));
                    let (mut ok, mut cancel) = (false, false);
                    let mut open = true;
                    // a real modal: the scene under it takes no taps, Esc cancels (ADR 0061)
                    crate::ds::surfaces::Dialog::new("tap-confirm", text.as_ref())
                        .width(360.0)
                        .open(&mut open)
                        .show_with_footer(
                            root.ctx(),
                            |_| {},
                            |f| {
                                ok = crate::ds::widgets::Button::new(&ui.i18n.t("editor-ok"))
                                    .kind(crate::ds::widgets::ButtonKind::Primary)
                                    .show(f)
                                    .clicked();
                                cancel =
                                    crate::ds::widgets::Button::new(&ui.i18n.t("editor-cancel"))
                                        .show(f)
                                        .clicked();
                            },
                        );
                    cancel |= !open;
                    if ok {
                        ui.confirm_done = ui.confirm.take();
                    } else if cancel {
                        ui.confirm = None;
                    }
                }
                // the object or its entity is gone
                None => ui.confirm = None,
            }
        }
        let mut chrome = std::mem::take(&mut ui.chrome);
        ui.hud.show(
            root.ctx(),
            &mut chrome,
            &ui.i18n,
            ui.shown_stats(),
            rss,
            gpu_bytes,
        );
        ui.chrome = chrome;
        ui.osk.end_frame(root.ctx());
        // kiosk software dimming (P6.3.2)
        if ui.dim_alpha > 0.0 {
            let rect = root.ctx().content_rect();
            egui::Area::new(egui::Id::unique("kiosk-dim"))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .interactable(false)
                .show(root.ctx(), |area| {
                    let a = (ui.dim_alpha.clamp(0.0, 1.0) * 255.0) as u8;
                    area.painter()
                        .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(a)); // style-ok: the dimming is black in every theme
                });
        }
    });
    host.egui_output(std::mem::take(&mut full.platform_output));
    (full, panel_out)
}

pub(super) fn draw_egui(
    g: &mut Gfx,
    ctx: &egui::Context,
    view: &wgpu::TextureView,
    ui: &mut UiState,
    frame: EguiFrame<'_>,
    window_size: (u32, u32),
    host: &mut dyn Host,
) -> (
    Vec<wgpu::CommandBuffer>,
    Option<Duration>,
    Option<PanelOutput>,
) {
    let raw = host.egui_input();
    // `ps` on macOS is a process spawn: only pay for it while the HUD shows the value
    let rss = if ui.hud.visible {
        host.rss_bytes()
    } else {
        None
    };
    let info = UiInfo {
        rss,
        gpu_bytes: g.gpu.mem.total(),
        background: g.renderer.palette().background,
        unix_ms: host.unix_ms(),
    };
    let (mut full, panel_out) = build_ui(ctx, raw, ui, frame, info, host);
    let primitives = ctx.tessellate(full.shapes, full.pixels_per_point);
    // the surface may be smaller than the window (fit_surface): scale points to it
    let surface_scale = if window_size.0 > 0 {
        g.config.width as f32 / window_size.0 as f32
    } else {
        1.0
    };
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [g.config.width, g.config.height],
        pixels_per_point: full.pixels_per_point * surface_scale,
    };
    for (id, deltas) in &full.textures_delta.set {
        for delta in deltas {
            g.egui
                .update_texture(&g.gpu.device, &g.gpu.queue, *id, delta);
        }
    }
    let mut encoder = g
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("egui"),
        });
    let mut cmds = g.egui.update_buffers(
        &g.gpu.device,
        &g.gpu.queue,
        &mut encoder,
        &primitives,
        &screen,
    );
    // blur the scene only under this frame's glass, before egui samples it (preview 5)
    crate::ds::surfaces::glass_rects(ctx, &mut g.glass);
    g.blur_regions.clear();
    let px = screen.pixels_per_point;
    for r in &g.glass {
        g.blur_regions
            .push([r.min.x * px, r.min.y * px, r.max.x * px, r.max.y * px]);
    }
    // the blur radius is in points: as soft on a Retina screen as at 1× (preview 5)
    g.renderer.set_backdrop_scale(&g.gpu, px);
    g.renderer.blur_backdrop(&mut encoder, &g.blur_regions);
    // blit the cached 3D scene onto the surface before egui paints over it (P8.2.1)
    g.renderer.present(&mut encoder, view);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        g.egui.render(&mut pass, &primitives, &screen);
    }
    for id in &full.textures_delta.free {
        g.egui.free_texture(id);
    }
    // applied above; egui 0.37 asserts (debug builds) that a dropped delta was handled
    full.textures_delta.clear();
    cmds.push(encoder.finish());
    let repaint = full
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.repaint_delay)
        .filter(|d| *d <= MAX_EGUI_REPAINT_DELAY);
    (cmds, repaint, panel_out)
}

/// Hands the renderer the sun in house coordinates (P5.2.2).
pub(super) fn apply_sun(
    renderer: &mut Renderer,
    gpu: &floorlight_render::GpuContext,
    house: &floorlight_house::House,
    sun: Option<floorlight_protocol::SunState>,
) {
    renderer.set_sun(
        gpu,
        sun.map(|x| floorlight_render::sun_direction(&x, house.north_deg)),
        sun.is_some_and(|x| x.day),
    );
}

/// The bound sensor objects of `house` that may feed a room's climate (P5.F.3).
pub(super) fn sensor_kinds(
    house: &House,
) -> Vec<(
    floorlight_protocol::EntityRef,
    Option<crate::overlay::format::ValueKind>,
)> {
    use floorlight_house::{ObjectKind, SensorKind};
    house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter(|o| {
            matches!(
                o.kind,
                ObjectKind::Sensor(SensorKind::Climate | SensorKind::Generic)
            )
        })
        .filter_map(|o| o.entity.as_ref().map(floorlight_house::Entity::to_ref))
        .filter(|e| e.domain() == "sensor")
        .map(|e| (e, None))
        .collect()
}

/// The detail panel's frame content for `object` (P8.4.1): kind icon and position, sub
/// line, chips, the room's sensors and "changed … ago".
pub(super) fn panel_info(
    app: &AppState,
    house: &floorlight_house::House,
    object: &floorlight_house::ObjectId,
    i18n: &I18n,
    unix_ms: u64,
) -> crate::panel::PanelInfo {
    use crate::ds::icon::Icon;
    use crate::overlay::format::{ValueKind, format_value};
    let mut info = crate::panel::PanelInfo::default();
    let Some((id, st, kind)) = app.panel_target(object) else {
        return info;
    };
    info.icon = Some(match kind.id() {
        "light" => Icon::Lightbulb,
        "switch" | "onoff" => Icon::Power,
        "contact" => Icon::DoorOpen,
        "cover" => Icon::Blinds,
        "climate" => Icon::Thermometer,
        "fan" => Icon::Fan,
        "lock" => Icon::Lock,
        "media" => Icon::Tv,
        "trigger" => Icon::Play,
        _ => Icon::Activity,
    });
    if let Some((n, total)) = app.kind_position(house, object) {
        let key = format!("panel-kind-{}", kind.id());
        let mut args = crate::FluentArgs::new();
        args.set("kind", i18n.t(&key).into_owned());
        args.set("pos", n as i64);
        args.set("total", total as i64);
        info.position = Some(i18n.t_args("panel-position", Some(&args)).into_owned());
    }
    // the room the object stands in
    let (floor, obj) = house
        .floors
        .iter()
        .enumerate()
        .find_map(|(fi, f)| f.objects.iter().find(|o| &o.id == object).map(|o| (fi, o)))
        .unzip();
    let room = floor.zip(obj).and_then(|(fi, o)| {
        let f = &house.floors[fi];
        floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1)).and_then(|r| {
            f.rooms
                .iter()
                .position(|x| x.id == r.id)
                .map(|ri| (fi, ri, r))
        })
    });
    // sub line: room · state (· brightness)
    let mut sub: Vec<String> = Vec::new();
    if let Some((_, _, r)) = room {
        sub.push(r.name.clone());
    }
    // numbers through the shared formatter (F6: the terrace showed `-1.3500000000238`)
    sub.push(crate::overlay::format::state_text(st, i18n));
    if let Some(floorlight_protocol::AttrValue::Num(b)) =
        floorlight_protocol::attr(&st.attributes, "brightness")
        && &*st.state == "on"
    {
        sub.push(format!("{:.0} %", b / 2.55));
    }
    info.sub = sub.join(" · ");
    // chips: the entity id, then light capabilities
    info.chips.push(id.id.as_str().to_owned());
    if kind.id() == "light" {
        let c = crate::devices::light_controls(st);
        if c.brightness {
            info.chips.push(i18n.t("panel-cap-dimmable").into_owned());
        }
        if c.color_temp.is_some() {
            info.chips.push(i18n.t("panel-cap-color-temp").into_owned());
        }
        if c.wheel {
            info.chips.push(i18n.t("panel-cap-color").into_owned());
        }
    }
    // the room's bound sensors (the effective room climate, P5.F.3)
    if let Some((fi, ri, r)) = room {
        let climate = crate::climate::effective_climate(house, &app.replica);
        if let Some(c) = climate.iter().find(|c| c.floor == fi && c.room == ri) {
            let mut rows = Vec::new();
            let fixed = [
                (&c.temperature, ValueKind::Temperature, "heat-temperature"),
                (&c.humidity, ValueKind::Humidity, "heat-humidity"),
                (&c.co2, ValueKind::Co2, "heat-co2"),
            ];
            let extra = c.values.iter().map(|e| (e, ValueKind::Generic));
            let all = fixed
                .iter()
                .filter_map(|(e, k, key)| e.as_ref().map(|e| (e, *k, Some(*key))))
                .chain(extra.map(|(e, k)| (e, k, None)));
            for (e, k, key) in all {
                let Some(s) = app.replica.view(e) else {
                    continue;
                };
                let mut value = String::new();
                format_value(&mut value, s, k, i18n.lang());
                let name = crate::panel::display_name(e, s).to_owned();
                let label = key.map_or_else(|| name.clone(), |k| i18n.t(k).into_owned());
                let history = app.replica.history();
                let spark = history
                    .series(e)
                    .map(|sid| {
                        let (_, it) = history.buckets(sid);
                        let v: Vec<f32> = it.map(|b| b.avg).filter(|v| v.is_finite()).collect();
                        let from = v.len().saturating_sub(60);
                        v[from..].to_vec()
                    })
                    .unwrap_or_default();
                rows.push(crate::panel::RoomRow {
                    label,
                    sub: name,
                    value,
                    spark,
                });
            }
            let mut args = crate::FluentArgs::new();
            args.set("room", r.name.clone());
            info.room = Some((i18n.t_args("panel-in-room", Some(&args)).into_owned(), rows));
        }
    }
    info.changed = crate::panel::changed_ago(i18n, st.last_changed, unix_ms);
    // the on/off card carries the tap hint for lights and switches (P8.4.2)
    if kind.id() == "media" {
        info.hint = Some(i18n.t("panel-hint-tap").into_owned());
    }
    info
}

/// The house's scenes, scripts and buttons as a row at the top (P7.1.4). Returns the one
/// clicked this frame.
pub(super) fn trigger_bar(
    ctx: &egui::Context,
    chrome: &mut crate::chrome::Chrome,
    app: &AppState,
    house: &House,
) -> Option<floorlight_protocol::EntityRef> {
    if house.triggers.is_empty() {
        return None;
    }
    let enabled = app.can_command();
    let mut clicked = None;
    chrome.show(ctx, crate::chrome::Slot::TopCenter, "trigger-bar", |ui| {
        crate::ds::surfaces::FloatingBar::show(ui, |ui| {
            for e in &house.triggers {
                let id = e.to_ref();
                let name = app.replica.view(&id).map_or_else(
                    || id.id.0.to_string(),
                    |s| crate::panel::display_name(&id, s).to_owned(),
                );
                let hit = ui
                    .add_enabled_ui(enabled, |ui| {
                        crate::ds::widgets::Button::new(&name)
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .icon(crate::ds::icon::Icon::Play)
                            .show(ui)
                            .clicked()
                    })
                    .inner;
                if hit {
                    clicked = Some(id);
                }
            }
        });
    });
    clicked
}
