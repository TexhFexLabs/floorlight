//! The open layers (ADR 0061): every dialog, popover, menu, sheet and the command palette
//! marks itself open for the pass it is drawn in. The shell reads the last pass before it
//! acts on Esc or back: while a layer is open, the key belongs to that layer (it closes
//! itself), never also to the page underneath (phase 11 review I1).

#[derive(Clone, Copy, Default)]
struct Open {
    pass: u64,
    count: u32,
}

fn id() -> egui::Id {
    egui::Id::unique("ds-open-layers")
}

/// Marks a layer open for the current pass.
pub fn mark(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let o = d.get_temp_mut_or_default::<Open>(id());
        if o.pass != pass {
            *o = Open { pass, count: 0 };
        }
        o.count += 1;
    });
}

/// Whether a layer was open in the last finished pass.
pub fn any_open(ctx: &egui::Context) -> bool {
    let last = ctx.cumulative_pass_nr().saturating_sub(1);
    ctx.data(|d| {
        d.get_temp::<Open>(id())
            .is_some_and(|o| o.pass == last && o.count > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_counts_for_the_next_pass_only() {
        let ctx = egui::Context::default();
        let mut o = ctx.run_ui(egui::RawInput::default(), |ui| mark(ui.ctx()));
        o.textures_delta.clear();
        assert!(any_open(&ctx));
        let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
        o.textures_delta.clear();
        assert!(!any_open(&ctx));
    }
}
