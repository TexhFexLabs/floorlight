//! The on-screen keyboard (P6.3.1, ADR 0029, decision D9): an egui panel at the bottom
//! that types into the focused text field. Kiosks have no keyboard; phones keep their own
//! unless the device asks for this one.
//!
//! egui drops a text field's focus when something else is clicked, so the keyboard
//! remembers the field and asks for its focus again at the start of every frame; its key
//! presses reach the field as `egui::Event`s in the next frame's input.

use crate::I18n;
use crate::app::settings::OskMode;
use crate::ds::icon::Icon;
use crate::ds::widgets::{Key, KeyKind};

/// The keys shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Qwertz,
    Qwerty,
    /// Digits and the characters of URLs and addresses.
    Symbols,
}

/// The layout for a UI language.
pub fn default_layout(lang: &str) -> Layout {
    if lang == "de" {
        Layout::Qwertz
    } else {
        Layout::Qwerty
    }
}

/// Logical px: the smallest key (a touch target at 800×480).
pub const KEY_MIN: f32 = 48.0;
/// The keyboard never takes more than this share of the screen height.
pub const MAX_HEIGHT_SHARE: f32 = 0.45;

const QWERTZ: [&str; 3] = ["qwertzuiopü", "asdfghjklöä", "yxcvbnmß"];
const QWERTY: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const SYMBOLS: [&str; 3] = ["1234567890", ".:/-_@?=&", "%#+~,;!*"];

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyAct {
    Char(char),
    Shift,
    Backspace,
    Enter,
    Space,
    Switch,
    Close,
}

#[derive(Debug)]
pub struct Osk {
    layout: Layout,
    /// Upper case for the next letter only.
    shift: bool,
    pending: Vec<egui::Event>,
    /// The text field it types into.
    target: Option<egui::Id>,
    /// Where it was drawn last frame (presses there keep the field).
    rect: egui::Rect,
    /// Closed by the user until another field gets the focus.
    dismissed: Option<egui::Id>,
    /// Key presses went into this frame's input.
    injected: bool,
    /// The last frame showed it.
    pub open: bool,
    /// Where the icon keys were drawn last: shift, backspace, enter, close (tests find
    /// them here, they have no text).
    icon_keys: [egui::Rect; 4],
    /// Every key's rect in the last frame (touch-size tests).
    key_rects: Vec<egui::Rect>,
}

impl Default for Osk {
    fn default() -> Self {
        Self {
            layout: Layout::Qwerty,
            shift: false,
            pending: Vec::new(),
            target: None,
            rect: egui::Rect::NOTHING,
            icon_keys: [egui::Rect::NOTHING; 4],
            key_rects: Vec::new(),
            dismissed: None,
            injected: false,
            open: false,
        }
    }
}

impl Osk {
    /// Whether the keyboard should show (D9).
    pub fn wanted(
        mode: OskMode,
        kiosk: bool,
        touch_editor: bool,
        last_touch: bool,
        text_focus: bool,
    ) -> bool {
        text_focus
            && match mode {
                OskMode::Always => true,
                OskMode::Never => false,
                OskMode::Auto => kiosk || touch_editor || last_touch,
            }
    }

    /// The text field it types into, if any.
    pub fn target(&self) -> Option<egui::Id> {
        self.target
    }

    /// Call inside the frame before any widget: queues the key presses of the last frame
    /// into this frame's input and keeps the field focused.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.target {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        // a typed key may lay the field out anew (a window resizes): one more frame shows it
        if std::mem::take(&mut self.injected) {
            ctx.request_repaint();
        }
    }

    /// Moves the queued key presses into `raw` (before `run_ui`) once the target field has
    /// focus. If a key tap caused the field to surrender focus on the previous frame, keeps
    /// the queue for one frame while [`Osk::begin_frame`] restores focus and asks for a
    /// repaint.
    pub fn inject(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.pending.is_empty() {
            self.injected = false;
            return;
        }
        let focused = self
            .target
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        if focused {
            self.injected = true;
            raw.events.append(&mut self.pending);
        } else {
            self.injected = true;
        }
    }

    /// Call after the frame's widgets: follows the focused text field.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(|m| m.focused());
        let typing = ctx.egui_wants_keyboard_input();
        let (pressed, pos) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos()));
        let in_osk = pos.is_some_and(|p| self.rect.contains(p));
        match focused {
            Some(id) if typing => {
                if self.dismissed != Some(id) {
                    self.dismissed = None;
                    self.target = Some(id);
                }
            }
            _ if pressed && !in_osk => {
                self.target = None;
                self.dismissed = None;
            }
            _ => {
                // Keep the target field focused across OSK taps so injected text arrives
                // on the very next frame (egui promotes request_focus at end_pass).
                if let Some(id) = self.target {
                    ctx.memory_mut(|m| m.request_focus(id));
                }
            }
        }
    }

    fn press(&mut self, act: KeyAct) {
        let key = |key: egui::Key| {
            [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        };
        match act {
            KeyAct::Char(c) => {
                let c = if self.shift {
                    c.to_uppercase().next().unwrap_or(c)
                } else {
                    c
                };
                self.shift = false;
                self.pending.push(egui::Event::Text(c.to_string()));
            }
            KeyAct::Space => self.pending.push(egui::Event::Text(" ".into())),
            KeyAct::Shift => self.shift = !self.shift,
            KeyAct::Backspace => self.pending.extend(key(egui::Key::Backspace)),
            KeyAct::Enter => {
                self.pending.extend(key(egui::Key::Enter));
                self.close();
            }
            KeyAct::Switch => {
                self.layout = match self.layout {
                    Layout::Symbols => Layout::Qwerty,
                    _ => Layout::Symbols,
                };
            }
            KeyAct::Close => self.close(),
        }
    }

    fn close(&mut self) {
        self.dismissed = self.target.take();
        self.shift = false;
    }

    /// Draws the keyboard as a bottom panel of `root` (with the other panels, so the free
    /// rect excludes it) when `show`. Each key press asks for one more frame.
    pub fn show(&mut self, root: &mut egui::Ui, i18n: &I18n, show: bool) {
        self.open = show && self.target.is_some();
        if !self.open {
            self.rect = egui::Rect::NOTHING;
            return;
        }
        if self.layout != Layout::Symbols {
            self.layout = default_layout(i18n.lang());
        }
        let screen = root.available_rect_before_wrap();
        let rows = match self.layout {
            Layout::Qwertz => QWERTZ,
            Layout::Qwerty => QWERTY,
            Layout::Symbols => SYMBOLS,
        };
        let longest = rows.iter().map(|r| r.chars().count()).max().unwrap_or(10) as f32;
        let gap = 4.0;
        let key_w = ((screen.width() - 16.0 - gap * (longest - 1.0)) / longest).max(KEY_MIN);
        let key_h =
            ((screen.height() * MAX_HEIGHT_SHARE - 16.0 - gap * 3.0) / 4.0).clamp(KEY_MIN, 64.0);
        let mut acts = Vec::new();
        let t = crate::ds::tokens(root.ctx());
        self.key_rects.clear();
        let shift_name = i18n.t("osk-shift");
        let back_name = i18n.t("osk-backspace");
        let enter_name = i18n.t("osk-enter");
        let close_name = i18n.t("osk-close");
        let resp = egui::Panel::bottom("on-screen-keyboard")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(t.panel)
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(root, |ui| {
                let top = ui.max_rect().min.y - 8.0;
                ui.painter().hline(
                    ui.max_rect().expand(8.0).x_range(),
                    top + 0.5,
                    egui::Stroke::new(1.0, t.line),
                );
                ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                let size = egui::vec2(key_w, key_h);
                let keys = &mut self.key_rects;
                let mut key = |ui: &mut egui::Ui, k: Key<'_>| {
                    let r = k.show(ui);
                    keys.push(r.rect);
                    r
                };
                for (r, row) in rows.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if r == 2 && self.layout != Layout::Symbols {
                            let k =
                                Key::icon(Icon::ArrowUp, &shift_name, size).selected(self.shift);
                            let r = key(ui, k);
                            self.icon_keys[0] = r.rect;
                            if r.clicked() {
                                acts.push(KeyAct::Shift);
                            }
                        }
                        for c in row.chars() {
                            let shown = if self.shift {
                                c.to_uppercase().collect::<String>()
                            } else {
                                c.to_string()
                            };
                            if key(ui, Key::new(&shown, size)).clicked() {
                                acts.push(KeyAct::Char(c));
                            }
                        }
                        if r == 2 {
                            let r = key(ui, Key::icon(Icon::Delete, &back_name, size));
                            self.icon_keys[1] = r.rect;
                            if r.clicked() {
                                acts.push(KeyAct::Backspace);
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    let switch = if self.layout == Layout::Symbols {
                        "ABC" // i18n-ok: a key cap
                    } else {
                        "?123" // i18n-ok: a key cap
                    };
                    if key(ui, Key::new(switch, size).kind(KeyKind::Function)).clicked() {
                        acts.push(KeyAct::Switch);
                    }
                    let space_w = (key_w * 5.0 + gap * 4.0).min(screen.width() * 0.5);
                    let space = i18n.t("osk-space");
                    if key(ui, Key::new(&space, egui::vec2(space_w, key_h))).clicked() {
                        acts.push(KeyAct::Space);
                    }
                    let k =
                        Key::icon(Icon::CornerDownLeft, &enter_name, size).kind(KeyKind::Accent);
                    let r = key(ui, k);
                    self.icon_keys[2] = r.rect;
                    if r.clicked() {
                        acts.push(KeyAct::Enter);
                    }
                    let r = key(ui, Key::icon(Icon::X, &close_name, size))
                        .on_hover_text(close_name.as_ref());
                    self.icon_keys[3] = r.rect;
                    if r.clicked() {
                        acts.push(KeyAct::Close);
                    }
                });
            });
        self.rect = resp.response.rect;
        let any = !acts.is_empty();
        for a in acts {
            self.press(a);
        }
        if any {
            root.ctx().request_repaint();
        }
    }

    /// The panel's rect in the last frame (tests, layout).
    pub fn rect(&self) -> egui::Rect {
        self.rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wanted_follows_d9() {
        use OskMode::*;
        assert!(
            !Osk::wanted(Auto, false, false, false, true),
            "mouse and keyboard"
        );
        assert!(Osk::wanted(Auto, true, false, false, true), "kiosk");
        assert!(Osk::wanted(Auto, false, true, false, true), "touch editor");
        assert!(Osk::wanted(Auto, false, false, true, true), "touch input");
        assert!(Osk::wanted(Always, false, false, false, true));
        assert!(!Osk::wanted(Never, true, true, true, true));
        assert!(
            !Osk::wanted(Always, true, true, true, false),
            "no text field"
        );
    }

    /// Runs one frame with a text field and the keyboard; returns the field's text.
    struct Rig {
        ctx: egui::Context,
        osk: Osk,
        text: String,
        events: Vec<egui::Event>,
        t: f64,
        shapes: Vec<egui::epaint::ClippedShape>,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                osk: Osk::default(),
                text: String::new(),
                events: Vec::new(),
                t: 0.0,
                shapes: Vec::new(),
            }
        }

        fn frame(&mut self, lang: &str) {
            self.t += 1.0 / 60.0;
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 480.0),
                )),
                time: Some(self.t),
                events: std::mem::take(&mut self.events),
                ..Default::default()
            };
            self.osk.inject(&self.ctx, &mut raw);
            let i18n = I18n::new(lang);
            let mut out = self.ctx.run_ui(raw, |ui| {
                self.osk.begin_frame(ui.ctx());
                self.osk.show(ui, &i18n, true);
                egui::Area::new(egui::Id::unique("field-area"))
                    .fixed_pos(egui::pos2(100.0, 40.0))
                    .show(ui.ctx(), |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.text)
                                .id(egui::Id::unique("field")),
                        );
                    });
                self.osk.end_frame(ui.ctx());
            });
            out.textures_delta.clear();
            self.shapes = out.shapes;
        }

        fn click(&mut self, pos: egui::Pos2, lang: &str) {
            // a hover frame first: egui needs it before a press counts on a text field
            self.events.push(egui::Event::PointerMoved(pos));
            self.frame(lang);
            for pressed in [true, false] {
                self.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
                self.frame(lang);
            }
            // the press's effects show in the next frame
            self.frame(lang);
        }

        /// The centre of the key labelled `label` in the last frame.
        fn key(&self, label: &str) -> egui::Pos2 {
            let icon = ["shift", "backspace", "enter", "close"]
                .iter()
                .position(|k| *k == label);
            if let Some(i) = icon {
                return self.osk.icon_keys[i].center();
            }
            fn walk(s: &egui::Shape, label: &str, found: &mut Option<egui::Pos2>) {
                match s {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        *found = Some(t.visual_bounding_rect().center());
                    }
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, label, found)),
                    _ => {}
                }
            }
            let mut found = None;
            for c in &self.shapes {
                walk(&c.shape, label, &mut found);
            }
            found.unwrap_or_else(|| panic!("no key {label}"))
        }

        fn focus_field(&mut self, lang: &str) {
            self.frame(lang);
            self.click(egui::pos2(110.0, 50.0), lang);
            // the keyboard shows from the frame after the focus
            self.frame(lang);
        }
    }

    #[test]
    fn typing_reaches_the_focused_field() {
        let mut r = Rig::new();
        r.focus_field("en");
        assert_eq!(r.osk.target(), Some(egui::Id::unique("field")));
        for k in ["h", "i"] {
            let p = r.key(k);
            r.click(p, "en");
        }
        r.frame("en");
        assert_eq!(r.text, "hi");
    }

    #[test]
    fn shift_is_one_shot_and_backspace_works() {
        let mut r = Rig::new();
        r.focus_field("en");
        let p = r.key("shift");
        r.click(p, "en");
        let p = r.key("A");
        r.click(p, "en");
        let p = r.key("b");
        r.click(p, "en");
        r.frame("en");
        assert_eq!(r.text, "Ab");
        let p = r.key("backspace");
        r.click(p, "en");
        r.frame("en");
        assert_eq!(r.text, "A");
    }

    #[test]
    fn umlauts_only_on_qwertz() {
        let mut r = Rig::new();
        r.focus_field("de");
        let _ = r.key("ü");
        let mut r = Rig::new();
        r.focus_field("en");
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.key("ü")));
        assert!(found.is_err());
    }

    #[test]
    fn symbols_layout_types_a_url() {
        let mut r = Rig::new();
        r.focus_field("en");
        let p = r.key("h");
        r.click(p, "en");
        let p = r.key("?123");
        r.click(p, "en");
        for k in [":", "7", "4"] {
            let p = r.key(k);
            r.click(p, "en");
        }
        r.frame("en");
        assert_eq!(r.text, "h:74");
    }

    #[test]
    fn osk_keys_are_44_at_touch() {
        for lang in ["de", "en"] {
            let mut r = Rig::new();
            r.focus_field(lang);
            assert!(r.osk.key_rects.len() >= 30, "{}", r.osk.key_rects.len());
            for k in &r.osk.key_rects {
                assert!(k.width() >= 44.0 && k.height() >= 44.0, "{lang}: {k:?}");
            }
        }
    }

    #[test]
    fn keys_fit_at_800x480() {
        let mut r = Rig::new();
        r.focus_field("de");
        let rect = r.osk.rect();
        assert!(rect.height() <= 480.0 * MAX_HEIGHT_SHARE + 24.0, "{rect:?}");
        assert!(
            rect.max.y <= 480.5 && rect.min.x >= -0.5 && rect.max.x <= 800.5,
            "{rect:?}"
        );
    }

    #[test]
    fn enter_closes_and_a_press_elsewhere_forgets_the_field() {
        let mut r = Rig::new();
        r.focus_field("en");
        let p = r.key("enter");
        r.click(p, "en");
        r.frame("en");
        assert!(!r.osk.open);
        r.click(egui::pos2(700.0, 30.0), "en");
        assert_eq!(r.osk.target(), None);
    }
}
