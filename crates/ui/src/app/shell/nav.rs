//! Navigation: pages, the back stack, deep links, the command palette (ADR 0061).

use super::*;

impl Shell {
    /// Navigates to `target`, guarding unsaved editor changes and syncing editor/settings
    /// state (P8.3.1, D9).
    pub(super) fn navigate_to(&mut self, target: Page, now_ms: u64, host: &mut dyn Host) {
        if self.ui.page == target {
            return;
        }
        // Every move away from a dirty settings form asks first: another settings tab
        // (the side navigation, the header's HA chip, a banner link) or another page
        // (P8.6.3, P10.5.1).
        let away = match (self.ui.page, target) {
            (Page::Settings(_), Page::Settings(_)) => {
                self.ui.settings.tab_dirty(self.ui.settings.tab)
            }
            (Page::Settings(_), _) => self.ui.settings.is_dirty(),
            _ => false,
        };
        if away {
            self.ui.leave_prompt = Some(LeaveTarget::Page(target));
            self.request_redraw();
            return;
        }
        self.navigate_unguarded(target, now_ms, host);
    }

    /// [`Self::navigate_to`] once the settings forms were saved or discarded.
    pub(super) fn navigate_unguarded(&mut self, target: Page, now_ms: u64, host: &mut dyn Host) {
        if self.ui.page == target {
            return;
        }
        // Settings → Settings only switches the tab (review M2)
        if let (Page::Settings(_), Page::Settings(tab)) = (self.ui.page, target) {
            self.ui.settings.tab = tab;
            self.ui.settings.phone_detail = !std::mem::take(&mut self.ui.settings.phone_list);
            self.ui.set_page(target);
            self.ui.dashboard.switch_page(target);
            if tab == crate::panels::settings::Tab::Backups {
                self.ui.settings_action =
                    Some(crate::panels::settings::SettingsAction::RefreshBackups);
            }
            self.request_redraw();
            return;
        }
        // Leaving a dirty editor asks first (P8.3.1, D9).
        if self.ui.page == Page::Editor && target != Page::Editor {
            if self.editor.as_ref().is_some_and(|e| e.dirty) {
                self.ui.leave_editor_prompt = Some(target);
                self.request_redraw();
                return;
            }
            self.editor = None;
            self.touch_lock.lock();
        }
        if target == Page::Editor {
            let admin = self.state.replica.role() == Some(floorlight_protocol::Role::Admin);
            if !admin || (self.ui.kiosk && !self.ui.touch_editor) {
                return;
            }
            if self.editor.is_none() {
                if self.ui.kiosk && self.ui.touch_editor {
                    self.touch_request(TouchRequest::OpenPad, now_ms, host);
                    return;
                }
                self.state.request_entities(&self.client);
                self.editor = Some(Editor::new(&self.scene.house, self.viewport()));
            }
        }
        self.ui.set_page(target);
        self.ui.dashboard.switch_page(target);
        match target {
            Page::Settings(tab) => {
                self.ui.process = host.process_info();
                self.ui.settings.open_with(tab, host.device_settings());
                if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                    self.ui.hub_settings_action =
                        Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
                    if self.ui.hub {
                        self.ui.devices_action =
                            Some(crate::panels::devices::DevicesAction::Refresh);
                    }
                }
            }
            _ => {
                self.ui.settings.open = false;
            }
        }
        if target != Page::Scene3d {
            self.ui.panel = None;
            self.ui.info_card = None;
        }
        self.sync_dashboard();
        self.request_redraw();
    }

    /// Goes back one page (browser back, Android back gesture, mouse back button, Esc on
    /// an empty screen): closes the top-most layer first (popover, then the detail panel
    /// or info card); a modal stays and keeps the back for itself. Returns whether
    /// anything happened (ADR 0061).
    pub fn go_back(&mut self, now_ms: u64, host: &mut dyn Host) -> bool {
        if self.ui.modal_open() {
            return false;
        }
        if self.ui.palette.open {
            self.ui.palette.close();
        } else if crate::ds::layers::any_open(&self.egui_ctx) {
            // a dialog, popover or menu the shell does not track: it closes on Esc in the
            // next pass, the page stays (phase 11 review I1/I2)
            self.ui.inject_escape = true;
        } else if self.ui.close_popovers()
            || self.ui.panel.take().is_some()
            || self.ui.info_card.take().is_some()
            || self.ui.room.take().is_some()
            || self.ui.alerts.open && {
                self.ui.alerts.open = false;
                true
            }
        {
        } else if self.ui.page.is_settings()
            && self.ui.settings.phone_detail
            && crate::ds::layout::Breakpoint::of(self.egui_ctx().content_rect().size())
                == crate::ds::layout::Breakpoint::Phone
        {
            // phone settings: detail → list first
            self.ui.settings.phone_detail = false;
        } else if let Some(prev) = self.ui.router.previous() {
            self.navigate_to(prev, now_ms, host);
        } else {
            return false;
        }
        self.request_redraw();
        self.flush(host);
        true
    }

    /// Opens a deep link (ADR 0073: `?page=&room=&show=&view=`, `floorlight://open?...`)
    /// once the house is loaded.
    pub fn open_deep_link(&mut self, link: floorlight_core::deeplink::DeepLink) {
        if link != floorlight_core::deeplink::DeepLink::default() {
            self.pending_link = Some(link);
            self.request_redraw();
        }
    }

    /// Runs a waiting deep link when the house has floors: page, floor, room framing, the
    /// object's panel or a saved view, resolved by [`crate::deeplink::resolve`].
    pub(super) fn apply_pending_link(&mut self, now_ms: u64, host: &mut dyn Host) {
        if self.scene.house.floors.is_empty() {
            return;
        }
        let Some(link) = self.pending_link.take() else {
            return;
        };
        let target = crate::deeplink::resolve(&self.scene.house, &link);
        if let Some(page) = target.page {
            self.navigate_to(crate::app::router::page_of(page), now_ms, host);
        }
        if let Some(fi) = target.floor
            && self.scene.house.floors.len() > 1
        {
            self.state.set_active_floor(Some(fi));
        }
        if let Some(room) = &target.room {
            let hit = self
                .scene
                .house
                .floors
                .iter()
                .enumerate()
                .find_map(|(fi, f)| {
                    f.rooms
                        .iter()
                        .position(|r| &r.id == room)
                        .map(|ri| (fi, ri))
                });
            if let Some((fi, ri)) = hit {
                self.state.focus_room(&self.scene.house, fi, ri);
            }
        }
        if let Some(id) = target.object {
            self.state.focus_object(&self.scene.house, &id);
            self.ui.panel = Some(crate::DetailPanel::new(id));
        }
        if let Some(vi) = target.view
            && let Some(v) = self.scene.house.views.get(vi)
        {
            self.state
                .camera
                .animate_to(crate::app::state::view_pose(v));
        }
        for what in &target.missing {
            tracing::info!(what, "deep link names something the house does not have");
        }
        self.request_redraw();
    }

    /// Opens the dashboard page on the given server id (P4.4.4).
    /// Runs a command palette result (P8.5.3): rooms fly, switchable objects and entities
    /// toggle, other objects fly and open their panel, pages navigate.
    pub(super) fn run_palette(
        &mut self,
        target: crate::search::Target,
        now_ms: u64,
        host: &mut dyn Host,
    ) {
        use crate::search::Target;
        let to_scene = |shell: &mut Self, host: &mut dyn Host| {
            if shell.ui.page != Page::Scene3d {
                shell.navigate_to(Page::Scene3d, now_ms, host);
            }
        };
        match target {
            Target::Room { floor, room } => {
                to_scene(self, host);
                self.state.focus_room(&self.scene.house, floor, room);
            }
            Target::Object(id) => {
                let entity = self
                    .scene
                    .house
                    .floors
                    .iter()
                    .flat_map(|f| &f.objects)
                    .find(|o| o.id == id)
                    .and_then(|o| o.entity.as_ref())
                    .map(floorlight_house::Entity::to_ref);
                match entity.filter(crate::search::switchable) {
                    Some(e) => self.palette_toggle(&e, now_ms),
                    None => {
                        to_scene(self, host);
                        self.state.focus_object(&self.scene.house, &id);
                        self.ui.panel = Some(crate::DetailPanel::new(id));
                    }
                }
            }
            Target::Entity(e) => {
                if crate::search::switchable(&e) {
                    self.palette_toggle(&e, now_ms);
                }
            }
            Target::Page(p) => self.navigate_to(p, now_ms, host),
            Target::Dashboard(id) => self.open_dashboard(&id, host),
            Target::HomeView => {
                to_scene(self, host);
                self.ui.camera_action = Some(crate::scene_chrome::CameraAction::Home);
            }
            Target::PairDevice => {
                self.navigate_to(
                    Page::Settings(crate::panels::settings::Tab::Devices),
                    now_ms,
                    host,
                );
            }
        }
        self.request_redraw();
    }

    pub fn open_dashboard(&mut self, server_id: &str, host: &mut dyn Host) {
        if self
            .ui
            .dashboard
            .open_server(server_id, self.state.replica.dashboards())
        {
            self.ui.set_page(Page::Dashboard);
            self.ui.settings.open = false;
            self.sync_dashboard();
            self.request_redraw();
        }
        self.flush(host);
    }

    /// Updates `Vis::DASHBOARD` and sends one `GetHistory` when the dashboard page is open.
    pub(super) fn sync_dashboard(&mut self) {
        let rev = self.state.replica.dashboards_rev();
        if rev != self.overlays_dash_rev {
            self.overlays_dash_rev = rev;
            self.rebuild_overlays();
        }
        let open = self.editor.is_none() && self.ui.dashboard.is_open();
        self.state
            .dashboards_shown(open, self.ui.dashboard.selected);
        if let Some(entities) = self.ui.dashboard.take_history_request(
            self.state.replica.dashboards(),
            self.state.replica.dashboards_rev(),
            self.state.controls_enabled(),
        ) && let Err(e) = self.client.send(ClientMsg::GetHistory { entities })
        {
            tracing::warn!(error = %e, "history request could not be queued");
        }
    }

    /// Switches between top-level pages (P4.4.3, P8.3.1).
    pub fn set_page(&mut self, page: Page, host: &mut dyn Host) {
        let now = self.last_frame_ms.unwrap_or(0);
        self.navigate_to(page, now, host);
        self.flush(host);
    }
}
