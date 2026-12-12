//! The editor and the leave guards: keys, undo, imports, the touch lock, saving.

use super::*;

impl Shell {
    /// Editor keys: `E` opens/closes the editor, `Tab` switches plan / 3D,
    /// Ctrl/Cmd+Z undoes, Ctrl/Cmd+Shift+Z redoes. Returns `true` if the key was used.
    pub(super) fn editor_key(&mut self, key: Key<'_>, now_ms: u64, host: &mut dyn Host) -> bool {
        let command = self.modifiers.ctrl || self.modifiers.logo;
        match key {
            Key::Char(c) if c.eq_ignore_ascii_case("s") && command => {
                self.save_house();
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("e") && !command => {
                match editor_key_action(self.editor.is_some(), self.ui.touch_editor, self.ui.kiosk)
                {
                    EditorKey::Close => {
                        if self.editor.as_ref().is_some_and(|e| e.dirty) {
                            self.save_house();
                        }
                        self.editor = None;
                        self.touch_lock.lock();
                        self.ui.set_page(Page::Scene3d);
                        self.ui.dashboard.switch_page(Page::Scene3d);
                    }
                    EditorKey::OpenFull => {
                        // the picker needs the entity list
                        self.state.request_entities(&self.client);
                        self.editor = Some(Editor::new(&self.scene.house, self.viewport()));
                        self.ui.set_page(Page::Editor);
                        self.ui.dashboard.switch_page(Page::Editor);
                        self.ui.settings.open = false;
                    }
                    EditorKey::OpenPad => {
                        self.touch_request(TouchRequest::OpenPad, now_ms, host);
                    }
                    EditorKey::Nothing => {}
                }
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("w") && !command => {
                let Some(e) = &mut self.editor else {
                    return false;
                };
                // through `set_tool`, so a drawing in progress is dropped (review M4)
                e.set_tool(if e.tool == Tool::Wall {
                    Tool::Select
                } else {
                    Tool::Wall
                });
                true
            }
            Key::Char(c)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall)
                    && c.chars()
                        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',') =>
            {
                if let Some(e) = &mut self.editor {
                    c.chars().for_each(|ch| e.wall.type_char(ch));
                }
                true
            }
            Key::Backspace if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                if let Some(e) = &mut self.editor {
                    e.wall.backspace();
                }
                true
            }
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                let vp = self.viewport();
                if let Some(e) = &mut self.editor
                    && let (Some(f), Some(h)) = (self.scene.house.floors.get(e.floor), e.hover)
                {
                    let cursor = e.plan.screen_to_floor(h, vp);
                    let opts = e.snap_opts();
                    e.wall.enter(f, cursor, opts);
                }
                true
            }
            // the area tool (P9.4): Enter closes the area, Esc drops it (or the tool)
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Area) => {
                if let Some(e) = &mut self.editor {
                    e.close_area(&self.scene.house);
                }
                true
            }
            // the void tool (1.3): Enter closes the outline into the edit
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Void) => {
                let cmd = self
                    .editor
                    .as_mut()
                    .and_then(|e| e.close_void(&self.scene.house));
                if let Some(cmd) = cmd {
                    self.apply_edit(cmd);
                }
                true
            }
            Key::Escape
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|e| matches!(e.tool, Tool::Area | Tool::Void)) =>
            {
                if let Some(e) = &mut self.editor {
                    if e.area.points.is_empty() {
                        e.tool = Tool::Select;
                    } else {
                        e.area.cancel();
                    }
                }
                true
            }
            // Esc drops the placement ghost (P8.12.1)
            Key::Escape
                if self.editor.as_ref().is_some_and(|e| {
                    matches!(e.tool, Tool::Object | Tool::Door | Tool::Window)
                }) =>
            {
                if let Some(e) = &mut self.editor {
                    e.drop_placement();
                }
                true
            }
            Key::Escape if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                let edit = self.editor.as_mut().and_then(|e| {
                    let cmd = e.finish_chain(&self.scene.house);
                    if cmd.is_none() {
                        e.tool = Tool::Select;
                    }
                    cmd
                });
                if let Some(cmd) = edit {
                    self.apply_edit(cmd);
                }
                true
            }
            Key::Tab if self.editor.is_some() => {
                if let Some(e) = &mut self.editor {
                    e.toggle_view();
                }
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("z") && command => {
                if self.editor.is_none() {
                    return false;
                }
                self.editor_undo(self.modifiers.shift);
                true
            }
            _ => false,
        }
    }

    /// Undoes (or with `redo`, redoes) the editor's last edit.
    pub(super) fn editor_undo(&mut self, redo: bool) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let touched = if redo {
            e.redo(&mut self.scene.house)
        } else {
            e.undo(&mut self.scene.house)
        };
        if let Some(floors) = touched {
            e.clamp_floor(&self.scene.house);
            self.rebuild_scene(&floors);
        }
        self.request_redraw();
    }

    /// Replaces the house with an imported one, opens it in the editor (unsaved) and shows
    /// the import report.
    pub(super) fn adopt_import(&mut self, result: Result<Import, String>, now_ms: u64) {
        match result {
            Ok(imp) => {
                if save_before_replacing(self.editor.as_ref()) {
                    self.save_house();
                }
                // the import replaces the core host's house; the host keeps a backup of
                // the previous version when it is saved (plan, Task 3.1.4)
                self.scene.house = imp.house;
                // frame the new house (its coordinates can be anywhere) (review M7)
                self.state.camera = floorlight_render::OrbitCamera::framing(
                    crate::app::state::bounds_or_default(&self.scene.house),
                );
                self.geometry.invalidate_all();
                self.rebuild_scene(&[]);
                if self.ui.kiosk {
                    // no editor on a kiosk (review I3): the imported house is saved at once
                    self.editor = None;
                    self.ui.set_page(Page::Scene3d);
                    self.ui.dashboard.switch_page(Page::Scene3d);
                    self.save_house();
                } else {
                    let mut e = Editor::new(&self.scene.house, self.viewport());
                    e.dirty = true;
                    self.editor = Some(e);
                    self.ui.set_page(Page::Editor);
                    self.ui.dashboard.switch_page(Page::Editor);
                    self.ui.settings.open = false;
                }
                let r = &imp.report;
                let skipped: u32 = r.skipped.values().sum();
                let mut args = crate::FluentArgs::new();
                args.set("walls", r.walls);
                args.set("openings", r.openings);
                args.set("rooms", r.rooms);
                args.set("objects", r.objects);
                args.set("skipped", skipped);
                let text = self
                    .ui
                    .i18n
                    .t_args("import-report", Some(&args))
                    .into_owned();
                tracing::info!(report = ?imp.report, "house imported");
                self.ui.notice_text = Some((text, now_ms + 6_000));
            }
            Err(e) => {
                tracing::warn!(error = %e, "import failed");
                self.ui.notice_text = Some((e, now_ms + 6_000));
            }
        }
        self.request_redraw();
    }

    /// Acts on what the touch widgets asked for.
    pub(super) fn touch_request(&mut self, req: TouchRequest, now_ms: u64, host: &mut dyn Host) {
        let notice = |ui: &mut UiState, key: &'static str| {
            ui.notice = Some((key, now_ms + 3_000));
        };
        match req {
            TouchRequest::OpenPad => {
                if host.has_pin() {
                    self.ui.pin_entry = Some(String::new());
                } else {
                    notice(&mut self.ui, "touch-pin-missing");
                }
            }
            TouchRequest::Submit(pin) => {
                let result = if host.has_pin() {
                    Some(self.touch_lock.try_unlock(now_ms, || host.check_pin(&pin)))
                } else {
                    None
                };
                match result {
                    Some(Unlock::Wait { .. }) => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wait");
                    }
                    Some(Unlock::Ok) => {
                        self.ui.pin_entry = None;
                        self.state.request_entities(&self.client);
                        let mut e = Editor::new(&self.scene.house, self.viewport());
                        e.scope = EditorScope::Touch;
                        self.editor = Some(e);
                        self.ui.set_page(Page::Editor);
                        self.ui.dashboard.switch_page(Page::Editor);
                        self.ui.settings.open = false;
                    }
                    _ => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wrong");
                    }
                }
            }
            TouchRequest::CancelPad => self.ui.pin_entry = None,
            TouchRequest::SetPin(pin) => match host.set_pin(&pin) {
                Ok(()) => {
                    self.ui.pin_setup = None;
                    notice(&mut self.ui, "touch-pin-saved");
                }
                Err(SetPinError::Format) => notice(&mut self.ui, "touch-pin-bad"),
                Err(SetPinError::Failed(e)) => {
                    tracing::error!(error = %e, "saving the PIN failed");
                    if let Some(ed) = &mut self.editor {
                        ed.message = Some(e);
                    }
                }
            },
            TouchRequest::CancelSetup => self.ui.pin_setup = None,
        }
        self.request_redraw();
    }

    /// Closes the touch editor once it has been idle for 2 minutes (saving its edits).
    pub(super) fn check_touch_lock(&mut self, now_ms: u64) {
        let touch = self
            .editor
            .as_ref()
            .is_some_and(|e| e.scope == EditorScope::Touch);
        if touch && !self.touch_lock.is_unlocked(now_ms) {
            if self.editor.as_ref().is_some_and(|e| e.dirty) {
                self.save_house();
            }
            self.editor = None;
            self.touch_lock.lock();
            self.ui.set_page(Page::Scene3d);
            self.ui.dashboard.switch_page(Page::Scene3d);
            self.request_redraw();
        }
    }

    /// Saves the house through the core host (`SaveHouse` on top of the known revision);
    /// the host validates it and keeps a backup. A second save waits for the first.
    pub(super) fn save_house(&mut self) {
        let doc: Box<str> = floorlight_house::model::to_ron_string(&self.scene.house).into();
        if self.state.replica.is_saving() {
            self.save_queue = Some(doc);
            return;
        }
        self.send_save(doc);
    }

    pub(super) fn send_save(&mut self, doc: Box<str>) {
        let msg = self.state.replica.save_house(self.scene.rev, doc);
        if let Err(e) = self.client.send(msg) {
            tracing::error!(error = %e, "the save could not be queued");
            if let Some(ed) = &mut self.editor {
                ed.message = Some(e.to_string());
            }
        }
    }

    /// The window is closing: edits are never lost.
    /// The window wants to close. `false`: a settings form has unsaved edits, so the
    /// save-or-discard question opens and the window stays; [`Self::take_quit`] tells when
    /// the answer allows closing (P10.5.1). Unsaved editor changes are saved.
    pub fn close_requested(&mut self) -> bool {
        if matches!(self.ui.page, Page::Settings(_)) && self.ui.settings.is_dirty() {
            self.ui.leave_prompt = Some(LeaveTarget::Quit);
            self.request_redraw();
            return false;
        }
        if self.editor.as_ref().is_some_and(|e| e.dirty) {
            self.save_house();
        }
        true
    }

    /// The save-or-discard question allowed closing the window (P10.5.1).
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.ui.quit_request)
    }

    /// Carries out the answer to the save-or-discard question (P10.5.1). Runs after the
    /// settings actions, so a save is handed on before the page changes.
    pub(super) fn leave_answer(&mut self, now_ms: u64, host: &mut dyn Host) {
        use crate::panels::settings::SaveOutcome;
        let Some(answer) = self.ui.leave_action.take() else {
            return;
        };
        let Some(target) = self.ui.leave_prompt.take() else {
            return;
        };
        match answer {
            LeaveAction::Cancel => {}
            LeaveAction::Discard => {
                self.ui.settings.discard();
                self.leave_to(target, now_ms, host);
            }
            LeaveAction::Save => {
                // every dirty form, not only the one the question names (Q-UI-3); a list
                // taken first, as a hub form stays dirty until the hub answers
                let mut dirty = Vec::new();
                for t in
                    std::iter::once(self.ui.settings.tab).chain(crate::panels::settings::Tab::ALL)
                {
                    if self.ui.settings.tab_dirty(t) && !dirty.contains(&t) {
                        dirty.push(t);
                    }
                }
                let mut saved = true;
                for tab in dirty {
                    match self.ui.settings.save_tab(tab) {
                        SaveOutcome::Saved(a) => {
                            self.ui.settings_action = Some(*a);
                            self.settings_actions(host);
                            if self.ui.settings.error().is_some() {
                                saved = false;
                                break;
                            }
                        }
                        // the form shows why it cannot be saved: stay on it
                        SaveOutcome::Invalid => {
                            if matches!(self.ui.page, Page::Settings(_)) {
                                self.navigate_unguarded(Page::Settings(tab), now_ms, host);
                            } else {
                                self.ui.settings.tab = tab;
                            }
                            saved = false;
                            break;
                        }
                        SaveOutcome::Nothing => {}
                    }
                }
                match target {
                    // every save is sent; a hub form stays dirty until the hub answers,
                    // so do not ask again
                    LeaveTarget::Quit if saved => {
                        if self.editor.as_ref().is_some_and(|e| e.dirty) {
                            self.save_house();
                        }
                        self.ui.quit_request = true;
                    }
                    _ if saved => self.leave_to(target, now_ms, host),
                    _ => {}
                }
            }
        }
        self.request_redraw();
    }

    pub(super) fn leave_to(&mut self, target: LeaveTarget, now_ms: u64, host: &mut dyn Host) {
        match target {
            // the settings window over the editor only switches its tab
            LeaveTarget::Page(Page::Settings(tab))
                if !matches!(self.ui.page, Page::Settings(_)) =>
            {
                self.ui.settings.tab = tab;
            }
            LeaveTarget::Page(p) => self.navigate_unguarded(p, now_ms, host),
            // only with nothing left unsaved; otherwise the question opens again
            LeaveTarget::Quit => self.ui.quit_request = self.close_requested(),
        }
    }

    /// Tells the host when unsaved settings edits appear or go (the web client's
    /// `beforeunload`; P10.5.1).
    pub(super) fn report_unsaved(&mut self, host: &mut dyn Host) {
        let dirty = matches!(self.ui.page, Page::Settings(_)) && self.ui.settings.is_dirty();
        if dirty != self.ui.unsaved_reported {
            self.ui.unsaved_reported = dirty;
            host.set_unsaved(dirty);
        }
    }
}
