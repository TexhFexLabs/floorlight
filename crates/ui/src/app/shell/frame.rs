//! The frame loop: preparing a frame, the 3D pass, the 2D pass and presenting it.

use super::*;

impl Shell {
    /// Sets up the surface and the renderers once the host has a window and a device.
    /// `window_size` is in physical pixels.
    pub fn attach_gfx(
        &mut self,
        gpu: GpuContext,
        surface: wgpu::Surface<'static>,
        window_size: (u32, u32),
        scale: f64,
        host: &mut dyn Host,
    ) {
        self.window_size = window_size;
        self.scale = scale;
        if window_size.0 > 0 && window_size.1 > 0 {
            self.state
                .camera
                .set_aspect(window_size.0 as f32 / window_size.1 as f32);
        }
        let max = gpu.device.limits().max_texture_dimension_2d;
        let (fw, fh) = fit_surface(window_size, max);
        let caps = surface.get_capabilities(&gpu.adapter);
        // a WebGPU canvas has no sRGB format: draw through an sRGB view of it
        let (format, view_formats) =
            floorlight_render::gpu::surface_formats(gpu.color_format, &caps.formats);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: fw.max(1),
            height: fh.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats,
        };
        if window_size.0 > 0 && window_size.1 > 0 {
            surface.configure(&gpu.device, &config);
        } else {
            self.suspended = true;
        }
        let mut renderer = Renderer::new(
            &gpu,
            gpu.color_format,
            (config.width, config.height),
            self.palette,
        );
        let objects = object_instances(&self.scene.house, &self.palette);
        renderer.set_house(&gpu, &self.scene.geometry, &objects);
        apply_sun(
            &mut renderer,
            &gpu,
            &self.scene.house,
            self.state.replica.sun(),
        );
        let egui = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.color_format,
            egui_wgpu::RendererOptions::default(),
        );
        self.gfx = Some(Gfx {
            surface,
            config,
            gpu,
            renderer,
            egui,
            backdrop: None,
            backdrop_rev: 0,
            glass: Vec::new(),
            blur_regions: Default::default(),
        });
        // a new renderer starts at its defaults: apply the quality preference again
        self.quality_pref = None;
        self.scene_dirty = true;
        self.last_camera = None;
        self.last_desaturation = -1.0;
        self.request_redraw();
        if std::mem::take(&mut self.ui.start_in_editor) {
            let mut e = Editor::new(&self.scene.house, self.viewport());
            e.dirty = true;
            self.editor = Some(e);
            self.ui.set_page(Page::Editor);
            self.ui.dashboard.switch_page(Page::Editor);
        }
        self.flush(host);
    }

    /// Draws one frame. Returns whether a frame was presented.
    pub fn redraw(&mut self, now_ms: u64, host: &mut dyn Host) -> bool {
        // no GPU yet (the web host requests it asynchronously): keep every pending update
        // for the first real frame
        if self.suspended || self.gfx.is_none() {
            return false;
        }
        // Nothing drawn on a lost device shows any more (Q-RENDER-1). The loss is seen on
        // the next frame, which any state change or input asks for.
        if self.gfx.as_ref().is_some_and(|g| g.gpu.health.is_lost()) {
            if !self.gpu_recovery_asked && gpu_recovery_due(self.first_frame_ms, now_ms) {
                self.gpu_recovery_asked = true;
                tracing::error!("GPU device lost: reloading");
                if !host.reload_page() {
                    host.restart();
                }
            }
            return false;
        }
        self.first_frame_ms.get_or_insert(now_ms);
        // After an idle pause the first frame advances time by one nominal frame, not by
        // the length of the pause (inertia would jump otherwise).
        let dt_ms = match self.last_frame_ms {
            Some(t) if self.animating => now_ms.saturating_sub(t) as f32,
            _ => 1000.0 / 60.0,
        }
        .min(100.0);
        self.last_frame_ms = Some(now_ms);
        let FramePrep {
            needs,
            show_overlays,
            prefs,
            camera,
            grey,
            heat_upload,
            sun,
            ..
        } = self.prepare_frame(now_ms, dt_ms, host);
        let mut new_prefs = prefs.clone();
        // where Auto stepped to is this device's next start (ADR 0065)
        if let Some(step) = self.auto_save.take() {
            new_prefs.auto_step = Some(step);
        }
        let touch = host.touch_device();
        let mut overlay_open = None;
        let mut overlay_dashboard = None;
        let Some(g) = &mut self.gfx else { return false };
        if self.quality_pref != Some(prefs.quality) {
            self.quality_pref = Some(prefs.quality);
            let level = match prefs.quality {
                floorlight_render::Quality::Auto => {
                    floorlight_render::auto_level(g.gpu.info.backend, &g.gpu.info.name, touch)
                }
                // Ultra is desktop-only (ADR 0045): a config naming it on the web or a
                // kiosk gets High
                floorlight_render::Quality::Ultra
                    if cfg!(target_arch = "wasm32") || self.ui.kiosk =>
                {
                    floorlight_render::Quality::High
                }
                q => q,
            };
            self.quality_resolution = 1.0;
            self.auto_quality = None;
            let mut level = level;
            if prefs.quality == floorlight_render::Quality::Auto {
                // the stored step, never above what Auto picks here
                let start = crate::app::quality::auto_start(level, prefs.auto_step);
                level = start.level;
                self.quality_resolution = start.resolution;
                let ceiling = floorlight_render::quality::auto_ceiling(&g.gpu.info.name);
                self.auto_quality =
                    Some(crate::app::quality::AutoQuality::new(start, ceiling, touch));
            } else if prefs.auto_step.is_some() {
                // a level picked by hand: Auto starts afresh when it is chosen again
                new_prefs.auto_step = None;
            }
            self.quality_step = Some(level);
        }
        // the first frames run before egui knows the display scale, and a window can move
        // to another screen: the DPR cap must follow (ADR 0065)
        let ppp = self.egui_ctx.pixels_per_point();
        if self.quality_step.is_none()
            && let Some((level, at)) = self.quality_applied
            && (at - ppp).abs() > 1e-3
        {
            self.quality_step = Some(level);
        }
        if let Some(level) = self.quality_step.take() {
            self.quality_applied = Some((level, ppp));
            tracing::info!(quality = level.as_str(), "quality");
            // Auto tunes its levels to the adapter (ADR 0049); a hand-picked level does not
            let settings = if self.auto_quality.is_some() {
                floorlight_render::QualitySettings::auto(level, &g.gpu.info.name)
            } else {
                floorlight_render::QualitySettings::of(level)
            }
            // Ultra supersamples less on HiDPI screens (ADR 0045); Mobile and Low cap the
            // effective DPR, and Auto's dynamic resolution goes below Low (ADR 0065)
            .for_display(self.egui_ctx.pixels_per_point())
            .with_resolution(self.quality_resolution);
            g.renderer.set_quality(&g.gpu, settings);
            self.ui.hud.quality = level.as_str();
        }
        // the effective DPR of the 3D scene, for measuring on phones (ADR 0065)
        self.ui.hud.render_dpr = self.egui_ctx.pixels_per_point()
            * g.renderer.render_size().0 as f32
            / g.renderer.size().0.max(1) as f32;
        // register, update or drop the blurred backdrop texture with egui (P8.2.2, D13)
        let b_rev = g.renderer.backdrop_revision();
        if b_rev != g.backdrop_rev {
            g.backdrop_rev = b_rev;
            match (g.backdrop, g.renderer.backdrop_view()) {
                (Some(id), Some(view)) => {
                    g.egui.update_egui_texture_from_wgpu_texture(
                        &g.gpu.device,
                        view,
                        wgpu::FilterMode::Linear,
                        id,
                    );
                }
                (None, Some(view)) => {
                    let id = g.egui.register_native_texture(
                        &g.gpu.device,
                        view,
                        wgpu::FilterMode::Linear,
                    );
                    g.backdrop = Some(id);
                }
                (Some(id), None) => {
                    g.egui.free_texture(&id);
                    g.backdrop = None;
                }
                (None, None) => {}
            }
            crate::ds::surfaces::set_backdrop(
                &self.egui_ctx,
                crate::ds::surfaces::BackdropTex(g.backdrop),
            );
        }
        if heat_upload {
            match self.source_heat.field_mut() {
                Some(f) => g.renderer.set_heat_field(&g.gpu, Some(f)),
                None => g.renderer.set_heat_field(&g.gpu, self.heat.field_mut()),
            }
        }
        // the sun (P5.2.2): shading, and the shadow map follows moving leaves
        if let Some(sun) = sun {
            apply_sun(&mut g.renderer, &g.gpu, &self.scene.house, sun);
        }
        if needs.leaves_moved {
            g.renderer.invalidate_shadow();
        }
        g.renderer.update_instances(&g.gpu, &self.changes);
        g.renderer.set_slot_states(&g.gpu, &self.slot_changes);
        let grid_elev = self
            .state
            .active_floor()
            .and_then(|i| self.scene.house.floors.get(i))
            .or_else(|| self.scene.house.floors.first())
            .map_or(0.0, |f| f.elevation);
        g.renderer.set_grid_elevation(&g.gpu, grid_elev);
        // the editor's plan is calm: no lamp glow (preview 4)
        let plan_view = self
            .editor
            .as_ref()
            .is_some_and(|e| e.view == EditorView::Plan);
        g.renderer.set_glow(!plan_view);
        // greyed out while disconnected (P2.1.6); a no-op unless the state changed
        g.renderer.set_desaturation(&g.gpu, grey);
        let (status, texture) = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => (AcquireStatus::Success, Some(t)),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => (AcquireStatus::Suboptimal, Some(t)),
            wgpu::CurrentSurfaceTexture::Timeout => (AcquireStatus::Timeout, None),
            wgpu::CurrentSurfaceTexture::Occluded => (AcquireStatus::Occluded, None),
            wgpu::CurrentSurfaceTexture::Outdated => (AcquireStatus::Outdated, None),
            wgpu::CurrentSurfaceTexture::Lost => (AcquireStatus::Lost, None),
            wgpu::CurrentSurfaceTexture::Validation => (AcquireStatus::Validation, None),
        };
        let mut panel_out = None;
        let mut presented = false;
        match (acquire_action(status, self.surface_retries), texture) {
            (AcquireAction::Draw | AcquireAction::DrawThenReconfigure, Some(frame)) => {
                self.surface_retries = 0;
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(g.gpu.color_format),
                    ..Default::default()
                });
                let scene = if needs.scene {
                    let cmd = g.renderer.render(&g.gpu, &camera);
                    self.scene_dirty = false;
                    self.last_camera = Some(camera);
                    self.last_desaturation = grey;
                    Some(cmd)
                } else {
                    None
                };
                self.last_frame_rendered_scene = needs.scene;
                let (egui_cmds, repaint, panel) = draw_egui(
                    g,
                    &self.egui_ctx,
                    &view,
                    &mut self.ui,
                    EguiFrame {
                        app: &self.state,
                        house: &self.scene.house,
                        house_rev: self.scene.rev,
                        editor: self.editor.as_mut(),
                        now_ms,
                        overlays: show_overlays.then_some(&self.overlays),
                        overlay_memory: &mut self.overlay_memory,
                        overlay_cmds: &mut self.overlay_cmds,
                        overlay_open: &mut overlay_open,
                        overlay_dashboard: &mut overlay_dashboard,
                        prefs: &mut new_prefs,
                        artwork: &mut self.artwork,
                        heat_sources: self.heat.sources(),
                        heat_entries: &self.heat_entries,
                        heat_rooms: self.heat.values(),
                        presence: show_overlays.then_some(&mut self.presence),
                    },
                    self.window_size,
                    host,
                );
                panel_out = panel;
                g.gpu.queue.submit(scene.into_iter().chain(egui_cmds));
                self.egui_repaint_at =
                    repaint.map(|d| now_ms + u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
                host.pre_present();
                g.gpu.queue.present(frame);
                if status == AcquireStatus::Suboptimal {
                    g.surface.configure(&g.gpu.device, &g.config);
                }
                presented = true;
                if self.animating || self.egui_repaint_at.is_some_and(|t| t <= now_ms) {
                    self.egui_repaint_at = None;
                    self.redraw = true;
                }
            }
            (AcquireAction::Reconfigure, _) => {
                self.scene_dirty |= needs.scene;
                self.surface_retries += 1;
                g.surface.configure(&g.gpu.device, &g.config);
                self.redraw = true;
            }
            (AcquireAction::Recreate, _) => {
                self.scene_dirty |= needs.scene;
                self.surface_retries += 1;
                match host.recreate_surface(&g.gpu.instance) {
                    Some(s) => {
                        g.surface = s;
                        g.surface.configure(&g.gpu.device, &g.config);
                        self.redraw = true;
                    }
                    None => tracing::error!("cannot recreate the surface"),
                }
            }
            (action, _) => {
                self.scene_dirty |= needs.scene;
                tracing::debug!(?status, ?action, "frame skipped");
            }
        }
        self.finish_frame(
            panel_out,
            overlay_open,
            overlay_dashboard,
            new_prefs,
            now_ms,
            host,
        );
        presented
    }

    /// The CPU half of a frame before the GPU and egui run: heatmap, theme, state, views
    /// and overlay layout.
    pub(super) fn prepare_frame(
        &mut self,
        now_ms: u64,
        dt_ms: f32,
        host: &mut dyn Host,
    ) -> FramePrep {
        if self.prefs.is_none() {
            // the first frame: this device's keyboard preference and identity too (P6.3.1, P8.3.3)
            let d = host.device_settings();
            self.ui.osk_mode = d.osk;
            self.ui.media_bar.settings = d.media.clone();
            self.ui.quick_bar.choice = d.quick.clone();
            self.ui.device_name_setting = d.device_name;
            self.default_view = d.default_view;
            self.location_room = d.location_room;
            self.set_ui_scale(d.ui_scale);
            self.ui.alerts.show = d.alert_show;
            self.set_hidden_ids(&d.hidden_floors, &d.hidden_rooms);
            self.refresh_room_first();
            self.start_view();
            // the kept theme choice, so the first palette is this device's (no flash)
            self.state.set_theme_choice(d.theme);
            self.ui.process = host.process_info();
        }
        let prefs = self.prefs.get_or_insert_with(|| host.prefs()).clone();
        // this device's profile from the hub (phase 10): never per frame, only on change
        if self.state.replica.profile_rev() != self.profile_seen {
            self.profile_seen = self.state.replica.profile_rev();
            self.on_profile(host);
        }
        self.device_do(now_ms, host);
        // the editor shows hidden floors and rooms; the viewer does not (P10.6.3)
        if self.editor.is_some() != self.hidden_in_editor {
            self.rebind_if_hidden_changed();
        }
        if self.state.replica.profile_conflicts() != self.conflicts_seen {
            self.conflicts_seen = self.state.replica.profile_conflicts();
            let text = self.ui.i18n.t("profile-conflict").into_owned();
            self.ui.notice_text = Some((text, now_ms + 6_000));
        }
        let prefs = self.prefs.clone().unwrap_or(prefs);
        // the motion preference applies at once, in every frame path (P8.6.3)
        let motion = crate::ds::motion::effective(prefs.motion, prefs.quality);
        crate::ds::set_motion(&self.egui_ctx, motion);
        // camera flights follow it too: 450 ms ease-in-out, a cut when Reduced (P8.8.3)
        self.state
            .camera
            .set_fly_ms(crate::ds::motion::fly_ms(motion));
        // the heatmap follows the preference; its rooms follow their sensors (never per
        // frame: only when a bound value changed)
        if self.sensor_kinds_changed() {
            self.rebuild_overlays();
            self.heat_stale = true;
            self.heat_entries =
                crate::features::heat_sources::discover(&self.scene.house, &self.state.replica);
            self.ui.heat_extra_changed = prefs.heat_extra.is_some();
        }
        // an extra heatmap source (power, signal strength, …) replaces the built-in one
        let extra = prefs.heat_extra.clone().filter(|_| self.editor.is_none());
        if std::mem::take(&mut self.ui.heat_extra_changed)
            || self.source_heat.source() != extra.as_ref()
        {
            self.source_heat.configure(
                &self.scene.house,
                extra,
                &self.state.replica,
                &mut self.state.policy,
            );
        } else {
            self.source_heat.apply_changes(
                &self.scene.house,
                &self.state.replica,
                self.state.dirty_bound(),
            );
        }
        let heat = prefs.heatmap.filter(|_| self.editor.is_none());
        if self.heat_stale || self.heat.value() != heat {
            self.heat_stale = false;
            self.heat.configure(
                &self.scene.house,
                heat,
                &self.state.replica,
                &mut self.state.policy,
            );
        } else {
            self.heat.apply_changes(
                &self.scene.house,
                &self.state.replica,
                self.state.dirty_bound(),
            );
        }
        // a theme switch (P5.3.1): new themes, a new mode or a day/night flip under Auto
        let theme_changed = if let Some(theme) = self.state.take_theme() {
            self.apply_theme(&theme);
            true
        } else {
            false
        };
        let source_upload = self.source_heat.take_upload();
        let heat_upload = self.heat.take_upload() || source_upload;
        let sun = self.state.take_sun();
        self.changes.clear();
        // the stage beside the docked panel, from the last UI pass (design §5.2)
        self.state.camera.set_stage_target(self.ui.stage);
        let mut needs = self.state.frame(now_ms, dt_ms, &mut self.changes);
        self.slot_changes.clear();
        // the editor's plan view shows every wall at full height
        let plan = self
            .editor
            .as_ref()
            .is_some_and(|e| e.view == EditorView::Plan);
        let mode = if plan {
            floorlight_render::views::WallMode::AllHigh
        } else {
            self.ui.wall_mode
        };
        self.state.set_wall_mode(mode);
        // the plan view looks down on the walls: never under a roof
        self.state.set_roofs(prefs.roof && !plan);
        let exploded = self.ui.exploded && self.editor.is_none();
        if exploded != self.state.exploded() {
            self.state.set_exploded(exploded);
        }
        let walls = self.state.views(now_ms, &mut self.slot_changes);
        self.animating = needs.keep_animating || walls;
        self.spin_wake_at = needs.spinning.then_some(now_ms + SPIN_FRAME_MS);

        let viewport = self.viewport();
        let size = self.gfx.as_ref().map_or(
            (self.window_size.0.max(1), self.window_size.1.max(1)),
            |g| (g.config.width, g.config.height),
        );
        let camera = match &self.editor {
            Some(e) if e.view == EditorView::Plan => {
                let f = self.scene.house.floors.get(e.floor);
                let (elev, top) = f.map_or((0.0, 3.0), |f| (f.elevation, f.elevation + f.height));
                e.plan.uniform(viewport, size, elev, top)
            }
            _ => self.state.camera.uniform(size),
        };
        let grey = if self.state.controls_enabled() {
            0.0
        } else {
            1.0
        };
        let quality_changed =
            self.quality_pref != Some(prefs.quality) || self.quality_step.is_some();
        needs.scene |= self.scene_dirty
            || theme_changed
            || heat_upload
            || sun.is_some()
            || !self.slot_changes.is_empty()
            || walls
            || self.last_camera.as_ref() != Some(&camera)
            || (grey - self.last_desaturation).abs() > f32::EPSILON
            || quality_changed;

        let show_overlays = self.editor.is_none() && self.ui.page == Page::Scene3d;
        // presence is drawn with the overlays only (review M2)
        self.state.set_presence_drawn(show_overlays);
        if show_overlays {
            // room tags lie along their back wall unless the walls are low (U38)
            self.overlays
                .set_walls_low(self.ui.wall_mode == floorlight_render::views::WallMode::AllLow);
            // overlays keep clear of the title, the status line and the tool group
            let sc = &self.ui.scene_chrome;
            self.overlays.set_keep_out(
                [Some(sc.tools_rect()), sc.title_rect, sc.status_rect]
                    .into_iter()
                    .flatten()
                    .filter(|r| r.is_positive())
                    .map(|r| {
                        (
                            glam::Vec2::new(r.min.x, r.min.y),
                            glam::Vec2::new(r.max.x, r.max.y),
                        )
                    }),
            );
            self.overlays.update(
                &self.state.camera,
                viewport,
                OverlayView {
                    replica: &self.state.replica,
                    density: prefs.marker_density,
                    active_floor: self.state.active_floor(),
                    exploded,
                    max_dist: OVERLAY_MAX_DIST_M,
                    label_dist: prefs.room_label_dist_m,
                },
            );
        }
        // nothing on an overlay is visible in the editor or on the dashboard page
        if show_overlays {
            self.state.overlays_shown(&self.overlays);
        } else {
            self.state
                .policy
                .clear_visible(crate::app::redraw::Vis::OVERLAY);
        }
        for (key, size, rgba) in self.state.take_artwork() {
            self.artwork.insert(&self.egui_ctx, key, size, &rgba);
        }
        self.prepare_underlays();
        for (entity, size, rgb, taken) in self.state.take_camera() {
            self.ui
                .cameras
                .insert(&self.egui_ctx, entity, size, &rgb, taken);
        }
        if !self.state.controls_enabled() {
            // unanswered requests are asked for again after the reconnect
            self.artwork.forget_requests();
            self.ui.dashboard.forget_history_request();
        }
        FramePrep {
            needs,
            _viewport: viewport,
            show_overlays,
            prefs,
            camera,
            grey,
            heat_upload,
            sun,
        }
    }

    /// What a frame does after egui ran: panel and overlay actions, editor commands,
    /// requests to the core host.
    pub(super) fn finish_frame(
        &mut self,
        panel_out: Option<PanelOutput>,
        overlay_open: Option<floorlight_house::ObjectId>,
        overlay_dashboard: Option<Box<str>>,
        new_prefs: DevicePrefs,
        now_ms: u64,
        host: &mut dyn Host,
    ) {
        if let Some(out) = panel_out {
            self.apply_panel(out, now_ms);
        }
        if let Some(id) = self.ui.trigger_request.take()
            && let Some(cmd) = crate::devices::trigger_command(&id)
            && self.state.send_command(cmd, &self.client, now_ms)
        {
            self.request_redraw();
        }
        if let Some(object) = self.ui.confirm_done.take()
            && self.state.confirm_tap(&object, &self.client, now_ms)
        {
            self.request_redraw();
        }
        self.apply_overlays(overlay_open, overlay_dashboard, new_prefs, now_ms, host);
        for entity in self.artwork.take_wanted() {
            if let Err(e) = self.client.send(ClientMsg::GetArtwork { entity }) {
                tracing::warn!(error = %e, "artwork request could not be queued");
            }
        }
        self.ask_camera(now_ms);
        self.finish_underlays(host);
        self.state
            .panel_shown(self.ui.panel.as_ref().map(|p| &p.object));
        if let Some(target) = self.ui.palette_pick.take() {
            self.run_palette(target, now_ms, host);
        }
        match self.ui.alert_action.take() {
            Some(crate::alerts_ui::AlertAction::Dashboard(server)) => {
                self.open_dashboard(&server, host);
            }
            Some(crate::alerts_ui::AlertAction::Object(id)) => {
                if self.ui.page != Page::Scene3d {
                    self.navigate_to(Page::Scene3d, now_ms, host);
                }
                let object = floorlight_house::ObjectId(id.clone());
                if self.state.focus_object(&self.scene.house, &object) {
                    self.ui.panel = Some(crate::DetailPanel::new(object));
                } else if let Some(contact) = self.state.focus_opening(&self.scene.house, &id) {
                    // a door or window: its info card (P8.4.4)
                    self.ui.info_card = Some(crate::info_card::InfoTarget::Contact(contact));
                }
                self.request_redraw();
            }
            None => {}
        }
        match self.ui.list_action.take() {
            Some(crate::lists::ListAction::Focus(id)) => {
                if self.ui.page == Page::List {
                    self.navigate_to(Page::Scene3d, now_ms, host);
                }
                self.state.focus_object(&self.scene.house, &id);
                self.ui.panel = Some(crate::DetailPanel::new(id));
                self.request_redraw();
            }
            Some(crate::lists::ListAction::RequestEntities) => {
                self.state.request_entities(&self.client);
            }
            Some(crate::lists::ListAction::Toggle(e)) => {
                // the list's inline switch (P8.6.4)
                self.palette_toggle(&e, now_ms);
                self.request_redraw();
            }
            Some(crate::lists::ListAction::Assign(entity)) => {
                let house = &self.scene.house;
                if let Some(e) = self.editor.as_mut()
                    && let Some(o) = e.selected_object(house)
                {
                    let cmd = floorlight_house::edit::EditCommand::SetEntity {
                        floor: house.floors[e.floor].id.clone(),
                        target: floorlight_house::edit::EntityTarget::Object(o.id.clone()),
                        entity: Some(floorlight_house::Entity::from_ref(&entity)),
                    };
                    e.pending.push(cmd);
                    self.request_redraw();
                }
            }
            None => {}
        }
        self.request_panel_history();
        self.request_card_history();
        let pending: Vec<_> = self
            .editor
            .as_mut()
            .map(|e| std::mem::take(&mut e.pending))
            .unwrap_or_default();
        for cmd in pending {
            self.apply_edit(cmd);
        }
        if let Some(redo) = self.ui.editor_undo.take() {
            self.editor_undo(redo);
        }
        if std::mem::take(&mut self.ui.editor_save) && self.editor.is_some() {
            self.save_house();
            self.request_redraw();
        }
        if std::mem::take(&mut self.ui.import_request) {
            host.pick_import();
            self.request_redraw();
        }
        if let Some(result) = host.take_import() {
            self.adopt_import(result, now_ms);
        }
        self.apply_pending_link(now_ms, host);
        if let Some(target) = self.ui.page_request.take() {
            self.navigate_to(target, now_ms, host);
        }
        // an open media player's panel wants its sound settings (P8.G.5)
        if let Some(p) = &self.ui.panel
            && let Some((id, _, kind)) = self.state.panel_target(&p.object)
            && kind.id() == "media"
        {
            let id = id.clone();
            self.state.ask_device_controls(&id, &self.client);
        }
        if let Some(action) = self.ui.leave_editor_action.take() {
            match action {
                LeaveEditorAction::SaveAndLeave(target) => {
                    self.save_house();
                    self.editor = None;
                    self.touch_lock.lock();
                    self.ui.leave_editor_prompt = None;
                    self.navigate_to(target, now_ms, host);
                }
                LeaveEditorAction::DiscardAndLeave(target) => {
                    let mut touched = Vec::new();
                    if let Some(e) = &mut self.editor {
                        while let Some(floors) = e.undo(&mut self.scene.house) {
                            touched.extend(floors);
                        }
                    }
                    if !touched.is_empty() {
                        self.rebuild_scene(&touched);
                    }
                    self.editor = None;
                    self.touch_lock.lock();
                    self.ui.leave_editor_prompt = None;
                    self.navigate_to(target, now_ms, host);
                }
            }
        }
        if let Some(theme_name) = self.ui.theme_pick_request.take() {
            self.apply_theme_pick(&theme_name, host);
        }
        self.settings_actions(host);
        self.leave_answer(now_ms, host);
        self.report_unsaved(host);
        if let Some(a) = self.ui.devices_action.take() {
            use crate::panels::devices::DevicesAction;
            let msgs = match a {
                // the paired devices (pairing tokens) and every device's profile (P10.5.4)
                DevicesAction::Refresh => vec![ClientMsg::ListDevices, ClientMsg::ListProfiles],
                DevicesAction::Revoke(id) => vec![ClientMsg::RevokeDevice { id }],
                DevicesAction::IssueCode(role) => vec![ClientMsg::IssueCode { role }],
                DevicesAction::Open(key) => vec![ClientMsg::GetProfile { target: Some(key) }],
                DevicesAction::Remove(target) => vec![
                    ClientMsg::DeviceAction {
                        target,
                        action: floorlight_protocol::DeviceActionKind::Remove,
                    },
                    ClientMsg::ListProfiles,
                ],
            };
            for msg in msgs {
                if let Err(e) = self.client.send(msg) {
                    tracing::warn!(error = %e, "device request could not be queued");
                }
            }
        }
        if let Some(a) = self.ui.hub_settings_action.take() {
            use crate::panels::hub_settings::HubSettingsAction;
            let msg = match a {
                HubSettingsAction::Refresh => ClientMsg::GetHubSettings,
                HubSettingsAction::Save(s) => ClientMsg::SetHubSettings(s),
                HubSettingsAction::SetCredentials { url, token } => ClientMsg::SetHaCredentials {
                    url: url.into(),
                    token: floorlight_protocol::Secret(token.into()),
                },
                HubSettingsAction::SelectHouse(stem) => {
                    ClientMsg::SelectHouse { stem: stem.into() }
                }
            };
            if let Err(e) = self.client.send(msg) {
                tracing::warn!(error = %e, "settings request could not be queued");
            }
        }
        if let Some(a) = self.ui.dashboard_setup_action.take() {
            use crate::dashboard::setup::DashboardSetupAction;
            match a {
                DashboardSetupAction::RefreshEntities => {
                    self.state.request_entities(&self.client);
                }
                DashboardSetupAction::Save(d) => {
                    if let Err(e) = self.client.send(ClientMsg::SetDashboards(d)) {
                        tracing::warn!(error = %e, "dashboards save could not be queued");
                    }
                }
            }
        }
        self.sync_dashboard();
        if let Some(cam) = self.ui.camera_action.take() {
            use crate::scene_chrome::CameraAction;
            match cam {
                CameraAction::ZoomIn => self.state.camera.zoom_step(1),
                CameraAction::ZoomOut => self.state.camera.zoom_step(-1),
                CameraAction::North => self.state.camera.face_north(),
                CameraAction::Home => {
                    let floor = self.state.active_floor().unwrap_or(0);
                    let pose = crate::app::state::home_pose(&self.scene.house, floor)
                        .unwrap_or_else(|| {
                            floorlight_render::OrbitCamera::framing(
                                crate::app::state::bounds_or_default(&self.scene.house),
                            )
                            .pose()
                        });
                    self.state.camera.animate_home(pose);
                }
            }
            self.request_redraw();
        }
        if let Some(on) = self.ui.media_show_request.take() {
            self.set_media_show(on, host);
        }
        if let Some(i) = self.ui.view_choice.take()
            && let Some(v) = self.scene.house.views.get(i)
        {
            self.state
                .camera
                .animate_to(crate::app::state::view_pose(v));
            self.request_redraw();
        }
        if let Some((name, home)) = self.ui.view_save_done.take()
            && let Some(e) = &self.editor
            && let Some(floor) = self.scene.house.floors.get(e.floor)
        {
            let p = self.state.camera.pose();
            let view = floorlight_house::View {
                name: name.trim().to_owned(),
                floor: floor.id.clone(),
                target: (p.target.x, p.target.y, p.target.z),
                yaw: p.yaw_deg,
                pitch: p.pitch_deg,
                dist: p.distance,
                home: false,
            };
            let mut cmds = vec![floorlight_house::edit::EditCommand::SaveView { view }];
            if home {
                cmds.push(floorlight_house::edit::EditCommand::SetHomeView {
                    floor: floor.id.clone(),
                    name: name.trim().to_owned(),
                });
            }
            self.apply_edit(floorlight_house::edit::EditCommand::Batch(cmds));
        }
        if let Some(req) = self.ui.touch_request.take() {
            self.touch_request(req, now_ms, host);
        }
        if let Some(choice) = self.ui.floor_request.take() {
            if let Some(e) = &mut self.editor {
                if let Some(i) = choice {
                    e.floor = i;
                    e.selection = None;
                    e.wall = Default::default();
                }
                self.state.set_active_floor(Some(e.floor));
            } else {
                self.state.set_active_floor(choice);
                if let Some(pose) =
                    choice.and_then(|i| crate::app::state::home_pose(&self.scene.house, i))
                {
                    self.state.camera.animate_home(pose);
                }
            }
            self.request_redraw();
        }
        self.flush(host);
    }

    /// Runs the egui half of a frame without a GPU (tests): the same UI, panel and action
    /// handling as [`Shell::redraw`], nothing painted.
    #[doc(hidden)]
    pub fn ui_pass_for_test(&mut self, now_ms: u64, host: &mut dyn Host) -> egui::FullOutput {
        let dt_ms = 1000.0 / 60.0;
        self.last_frame_ms = Some(now_ms);
        let FramePrep {
            needs,
            show_overlays,
            prefs,
            camera,
            grey,
            ..
        } = self.prepare_frame(now_ms, dt_ms, host);
        self.quality_pref = Some(prefs.quality);
        self.quality_step = None;
        if needs.scene {
            self.scene_dirty = false;
            self.last_camera = Some(camera);
            self.last_desaturation = grey;
            self.scene_renders_no_gfx += 1;
        }
        self.last_frame_rendered_scene = needs.scene;
        let mut new_prefs = prefs;
        let mut overlay_open = None;
        let mut overlay_dashboard = None;
        let raw = host.egui_input();
        let info = UiInfo {
            rss: None,
            gpu_bytes: 0,
            background: [0.0, 0.0, 0.0, 1.0],
            unix_ms: host.unix_ms(),
        };
        let (mut full, panel_out) = build_ui(
            &self.egui_ctx,
            raw,
            &mut self.ui,
            EguiFrame {
                app: &self.state,
                house: &self.scene.house,
                house_rev: self.scene.rev,
                editor: self.editor.as_mut(),
                now_ms,
                overlays: show_overlays.then_some(&self.overlays),
                overlay_memory: &mut self.overlay_memory,
                overlay_cmds: &mut self.overlay_cmds,
                overlay_open: &mut overlay_open,
                overlay_dashboard: &mut overlay_dashboard,
                prefs: &mut new_prefs,
                artwork: &mut self.artwork,
                heat_sources: self.heat.sources(),
                heat_entries: &self.heat_entries,
                heat_rooms: self.heat.values(),
                presence: show_overlays.then_some(&mut self.presence),
            },
            info,
            host,
        );
        // no GPU: the font atlas upload is dropped on purpose
        full.textures_delta.clear();
        self.finish_frame(
            panel_out,
            overlay_open,
            overlay_dashboard,
            new_prefs,
            now_ms,
            host,
        );
        full
    }
}
