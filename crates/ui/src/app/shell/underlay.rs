//! The shell's floor-plan underlay hooks (1.3, ADR 0067): the editor's import goes to the
//! hub's asset store, the stored image is laid under the edited floor, and the floor's
//! texture is fetched once and handed to the editor.

use floorlight_protocol::ClientMsg;

use super::Shell;
use crate::app::host::{FilePurpose, Host, PickedFile};

impl Shell {
    /// Before egui runs: received images become textures, the edited floor's texture goes
    /// to the editor.
    pub(super) fn prepare_underlays(&mut self) {
        for (id, px, luma) in self.state.take_assets() {
            self.underlays.insert(&self.egui_ctx, id, px, &luma);
        }
        let house = &self.scene.house;
        if let Some(e) = self.editor.as_mut() {
            e.underlay_tex = e
                .underlay(house)
                .map(|u| u.asset.clone())
                .and_then(|id| self.underlays.lookup(&id).map(|t| (id, t)));
        }
    }

    /// After egui ran: the editor's import asks for a file, stored uploads become edits,
    /// missing textures are asked for.
    pub(super) fn finish_underlays(&mut self, host: &mut dyn Host) {
        if let Some(e) = self.editor.as_mut()
            && std::mem::take(&mut e.underlay_import)
        {
            host.pick_file(FilePurpose::Underlay);
        }
        for (req, result) in self.state.take_asset_stored() {
            let Some(answer) = self.underlay_upload.stored(req, result) else {
                continue;
            };
            let house = &self.scene.house;
            if let Some(e) = self.editor.as_mut() {
                match answer {
                    Ok((floor, id, px)) => {
                        if let Some(cmd) = e.place_underlay(house, &floor, &id, px) {
                            e.pending.push(cmd);
                        }
                    }
                    Err(key) => e.message = Some(key.into()),
                }
            }
            self.request_redraw();
        }
        if !self.state.controls_enabled() {
            self.underlay_upload.forget();
        }
        for id in self.underlays.take_wanted() {
            self.send(ClientMsg::GetAsset { id });
        }
    }

    /// A picked floor-plan image: uploaded for the edited floor.
    pub(super) fn underlay_picked(&mut self, f: &PickedFile) {
        let house = &self.scene.house;
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        let Some(floor) = e.floor_id(house).cloned() else {
            return;
        };
        match self.underlay_upload.begin(floor, f) {
            Ok(msg) => self.send(msg),
            Err(key) => e.message = Some(key.into()),
        }
        self.request_redraw();
    }
}
