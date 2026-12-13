//! Input and time: pointer, gestures, keys, timers and the wake-up from the core host.

use super::*;

impl Shell {
    /// The mouse moved to `pos` (logical pixels).
    pub fn cursor_moved(&mut self, pos: Vec2, now_ms: u64, host: &mut dyn Host) {
        self.cursor = pos;
        if let Some(e) = &mut self.editor {
            e.hover = Some(pos);
            if e.tool != Tool::Select {
                // live previews follow the pointer
                self.request_redraw();
            }
        }
        self.pointer(PointerEvent::Move { id: 0, pos }, now_ms, host);
    }

    /// Whether a pointer event at `pos` (logical pixels) belongs to egui; see
    /// [`PointerRoute`].
    pub fn pointer_to_egui(&mut self, phase: PointerPhase, pos: Vec2) -> bool {
        let p = egui::pos2(pos.x, pos.y);
        let over = over_egui(self.egui_ctx.layer_id_at(p), self.ui.egui_free_rect, p);
        let using = self.egui_ctx.egui_is_using_pointer();
        self.route.to_egui(phase, over, using)
    }

    /// A pointer event (mouse, touch, wheel) in logical pixels.
    pub fn pointer(&mut self, ev: PointerEvent, now_ms: u64, host: &mut dyn Host) {
        if matches!(ev, PointerEvent::Down { .. } | PointerEvent::Wheel { .. }) {
            // from now on a late profile no longer moves the camera (P10.6.1)
            self.user_input = true;
        }
        let activity = match ev {
            PointerEvent::Down { button, .. } => Activity::Press {
                touch: button == crate::PointerButton::Touch,
            },
            PointerEvent::Up { .. } | PointerEvent::Cancel { .. } => Activity::Release,
            _ => Activity::Move,
        };
        if self.kiosk_activity(activity, now_ms, host) {
            return;
        }
        if matches!(ev, PointerEvent::Down { .. } | PointerEvent::Wheel { .. }) {
            self.showcase_input(now_ms);
        }
        self.check_touch_lock(now_ms);
        self.touch_lock.on_input(now_ms);
        self.gesture_buf.clear();
        self.gestures.on_pointer(ev, now_ms, &mut self.gesture_buf);
        self.apply_gestures(now_ms);
        self.flush(host);
    }

    pub(super) fn apply_gestures(&mut self, now_ms: u64) {
        // no window size yet: nothing to aim at
        if self.window_size.0 == 0 || self.window_size.1 == 0 {
            return;
        }
        // gestures and the camera work in logical window pixels, whatever the surface size
        let viewport = self.viewport();
        let mut redraw = false;
        if let Some(editor) = &mut self.editor {
            let mut edits = Vec::new();
            for i in 0..self.gesture_buf.len() {
                let (r, edit) = editor_gesture(
                    editor,
                    &mut self.state,
                    &self.scene.house,
                    self.gesture_buf[i],
                    viewport,
                );
                redraw |= r;
                edits.extend(edit);
            }
            for cmd in edits {
                self.apply_edit(cmd);
            }
            if redraw {
                self.request_redraw();
            }
            return;
        }
        if self.ui.dashboard.is_open() {
            // on the dashboard page, horizontal swipe switches servers; no 3D orbit/pan/tap
            let count = self
                .state
                .replica
                .dashboards()
                .map_or(0, |d| d.servers.len());
            for i in 0..self.gesture_buf.len() {
                if let Gesture::Swipe(dir) = self.gesture_buf[i]
                    && self.ui.dashboard.swipe(dir, count)
                {
                    redraw = true;
                }
            }
            if redraw {
                self.sync_dashboard();
                self.request_redraw();
            }
            return;
        }
        // the settings and list pages cover the 3D view: nothing reaches the scene
        // behind them (a tap there switched lamps, 1.1.2)
        if self.ui.page != Page::Scene3d {
            return;
        }
        for i in 0..self.gesture_buf.len() {
            let gesture = self.gesture_buf[i];
            // with a panel (or room sheet) open, a tap on the 3D view only closes it
            if (self.ui.panel.is_some() || self.ui.room.is_some())
                && matches!(gesture, Gesture::Tap(_))
            {
                self.ui.panel = None;
                self.ui.room = None;
                redraw = true;
                continue;
            }
            let out = self
                .state
                .on_gesture(gesture, viewport, &self.client, now_ms);
            if matches!(gesture, Gesture::LongPress(_)) {
                self.gestures
                    .set_hold_adjusts(self.state.holds_adjustable());
            }
            redraw |= out.redraw;
            if out.blocked
                && let Gesture::Tap(p) | Gesture::LongPress(p) = gesture
            {
                self.ui.blocked_hint = Some((p, now_ms + BLOCKED_HINT_MS));
                redraw = true;
            }
            if let Some(object) = out.open_panel {
                self.ui.panel = Some(crate::DetailPanel::new(object));
                redraw = true;
            }
            if let Some((floor, room)) = out.open_room {
                self.ui.room = Some(crate::features::room_view::RoomSheet::new(floor, room));
                redraw = true;
            }
            if let Some(object) = out.confirm {
                self.ui.confirm = Some(object);
                redraw = true;
            }
            if let Some(server_id) = out.open_dashboard
                && self
                    .ui
                    .dashboard
                    .open_server(&server_id, self.state.replica.dashboards())
            {
                self.ui.set_page(Page::Dashboard);
                self.ui.settings.open = false;
                self.sync_dashboard();
                redraw = true;
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// The modifier keys changed (`Alt` turns snapping off in the editor).
    pub fn set_modifiers(&mut self, m: Modifiers, host: &mut dyn Host) {
        self.modifiers = m;
        if let Some(e) = &mut self.editor {
            e.snap_enabled = !m.alt;
            self.request_redraw();
        }
        self.flush(host);
    }

    /// A key press. `consumed`: egui used it (a text field has focus). Returns whether
    /// the shell used it.
    pub fn key(
        &mut self,
        key: Key<'_>,
        repeat: bool,
        consumed: bool,
        now_ms: u64,
        host: &mut dyn Host,
    ) -> bool {
        if self.kiosk_activity(Activity::Key, now_ms, host) {
            return true;
        }
        self.showcase_input(now_ms);
        let command = self.modifiers.ctrl || self.modifiers.logo;
        let used = if key == Key::F3 && !repeat {
            self.ui.hud.visible = !self.ui.hud.visible;
            true
        } else if matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("s"))
            && command
            && matches!(self.ui.page, Page::Settings(_))
        {
            // ⌘S / Ctrl+S saves the open settings form (P10.5.1)
            let tab = self.ui.settings.tab;
            if let crate::panels::settings::SaveOutcome::Saved(a) = self.ui.settings.save_tab(tab) {
                self.ui.settings_action = Some(*a);
                self.settings_actions(host);
            }
            true
        } else if matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("k")) && command {
            // ⌘K / Ctrl+K: the command palette (P8.5.3)
            self.ui.palette.toggle();
            true
        } else if key == Key::Escape && self.ui.palette.open {
            self.ui.palette.close();
            true
        } else if key == Key::Escape
            && (self.ui.modal_open() || crate::ds::layers::any_open(&self.egui_ctx))
        {
            // a modal, popover or menu owns Esc: it closes itself in its own pass, and the
            // page under it stays (ADR 0061, phase 11 review I1)
            false
        } else if key == Key::Escape && self.ui.close_popovers() {
            true
        } else if key == Key::Escape
            && (self.ui.panel.take().is_some()
                || self.ui.info_card.take().is_some()
                || self.ui.room.take().is_some())
        {
            // Escape closes the detail panel first, then the info card (P8.4.4)
            true
        } else if !consumed && self.editor_key(key, now_ms, host) {
            true
        } else if key == Key::Escape && !consumed && self.editor.is_none() {
            // nothing left to close: Esc goes back like the browser (ADR 0061)
            self.go_back(now_ms, host)
        } else {
            false
        };
        if used {
            self.request_redraw();
        }
        self.flush(host);
        used
    }

    /// The time from [`Shell::next_wake_ms`] was reached: long-press polls, the touch
    /// lock, egui's repaint and command timeouts.
    pub fn timer(&mut self, now_ms: u64, host: &mut dyn Host) {
        let mut fx = std::mem::take(&mut self.idle_effects);
        // the local time only on kiosks (it may ask the OS for the offset)
        let day = if self.ui.kiosk {
            host.local_day_ms()
        } else {
            0
        };
        if let Some(m) = self.idle_machine(now_ms, host)
            && m.next_deadline_ms().is_some_and(|d| d <= now_ms)
        {
            m.tick(now_ms, day, &mut fx);
        }
        self.idle_effects = fx;
        self.apply_idle_effects(host);
        // the touch editor locks itself after 2 minutes without input
        self.check_touch_lock(now_ms);
        self.gesture_buf.clear();
        self.gestures.poll(now_ms, &mut self.gesture_buf);
        self.apply_gestures(now_ms);
        if self.egui_repaint_at.is_some_and(|t| t <= now_ms) {
            self.egui_repaint_at = None;
            self.request_redraw();
        }
        if self.showcase_wake_at.is_some_and(|t| t <= now_ms) {
            self.showcase_step(now_ms, host);
        }
        self.saver_arm(now_ms);
        if self.saver_wake_at.is_some_and(|t| t <= now_ms) {
            self.saver_step(now_ms);
        }
        if self.spin_wake_at.is_some_and(|t| t <= now_ms) {
            self.spin_wake_at = None;
            self.request_redraw();
        }
        // Revert timed-out commands now, even if no frame can be drawn (minimised):
        // a deadline left overdue would make the host's loop spin (review I1).
        let deadline_due = self
            .state
            .replica
            .next_deadline_ms()
            .is_some_and(|d| d <= now_ms);
        if deadline_due && self.state.tick(now_ms) {
            self.request_redraw();
        }
        // a throttled numeric value is due (P4.1.2)
        if self.state.policy.take_due(now_ms) {
            self.request_redraw();
        }
        // a drag value held back while the finger rests (1.3 direct manipulation)
        if self.state.adjust_poll(&self.client, now_ms) {
            self.request_redraw();
        }
        // the open camera panel's next snapshot (1.3)
        self.ask_camera(now_ms);
        self.flush(host);
    }

    /// When the host must call [`Shell::timer`] next (ms since start); `None`: only on
    /// input or server messages (idle = 0 frames).
    pub fn next_wake_ms(&self) -> Option<u64> {
        next_wake_ms(&[
            self.editor
                .as_ref()
                .filter(|e| e.scope == EditorScope::Touch)
                .and_then(|_| self.touch_lock.next_lock_ms()),
            self.gestures.next_poll_ms(),
            self.state.replica.next_deadline_ms(),
            self.egui_repaint_at,
            self.spin_wake_at,
            self.showcase_wake_at,
            self.saver_wake_at,
            self.state.next_wake_ms(),
            self.ui.cameras.schedule.next_due_ms(),
            self.idle
                .as_ref()
                .and_then(crate::kiosk::IdleMachine::next_deadline_ms),
        ])
    }

    /// Server messages are waiting in the client end.
    pub fn wake(&mut self, now_ms: u64, host: &mut dyn Host) {
        self.state.replica.set_wall_clock(host.unix_ms());
        if self.state.on_server_msgs(&self.client, now_ms) {
            self.request_redraw();
        }
        if !self.state.controls_enabled() {
            self.ui.dashboard.forget_history_request();
        }
        self.sync_dashboard();
        self.sync_house(now_ms, host);
        if let Some((ok, error)) = self.state.take_credentials_result() {
            let text = if ok {
                self.ui.i18n.t("credentials-stored").into_owned()
            } else {
                let mut args = crate::FluentArgs::new();
                args.set("error", error.as_deref().unwrap_or("?").to_string());
                self.ui
                    .i18n
                    .t_args("credentials-refused", Some(&args))
                    .into_owned()
            };
            self.ui.notice_text = Some((text, now_ms + 6_000));
            self.request_redraw();
        }
        if let Some(e) = self.state.take_protocol_error() {
            let mut args = crate::FluentArgs::new();
            args.set("error", e.to_string());
            let text = self
                .ui
                .i18n
                .t_args("protocol-mismatch", Some(&args))
                .into_owned();
            self.ui.notice_text = Some((text, now_ms + 3_600_000));
            self.request_redraw();
        }
        self.flush(host);
    }
}
