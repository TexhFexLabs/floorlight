//! QR codes for pairing (P6.6.3): the admin's "issue code" view shows the hub's pairing
//! page with the code filled in, for a phone to scan. The URL carries the short-lived
//! code only, never a token.

/// Modules of light border around the code (the QR standard's quiet zone).
pub const QUIET_ZONE: usize = 4;
/// The smallest module size that phone cameras read reliably from a screen.
pub const MIN_MODULE_PX: f32 = 4.0;

/// An encoded QR code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrImage {
    pub size: usize,
    modules: Vec<bool>,
}

impl QrImage {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }
}

/// Encodes `text` with error correction level M.
pub fn encode(text: &str) -> Option<QrImage> {
    let q = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let n = usize::try_from(q.size()).ok()?;
    let mut modules = Vec::with_capacity(n * n);
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            modules.push(q.get_module(x, y));
        }
    }
    Some(QrImage { size: n, modules })
}

/// The pairing page with `code` filled in.
pub fn pair_url(base: &str, code: &str) -> String {
    format!("{}/pair?code={code}", base.trim_end_matches('/'))
}

/// Paints `qr` dark on light (whatever the theme: scanners need it) at most `max_px`
/// wide, with the quiet zone.
pub fn paint(ui: &mut egui::Ui, qr: &QrImage, max_px: f32) -> egui::Response {
    let cells = qr.size + 2 * QUIET_ZONE;
    let module = (max_px / cells as f32).floor().max(MIN_MODULE_PX);
    let side = module * cells as f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, egui::Color32::WHITE); // style-ok: QR codes are dark on light
    for y in 0..qr.size {
        for x in 0..qr.size {
            if qr.dark(x, y) {
                let min = rect.min
                    + egui::vec2(
                        (x + QUIET_ZONE) as f32 * module,
                        (y + QUIET_ZONE) as f32 * module,
                    );
                p.rect_filled(
                    egui::Rect::from_min_size(min, egui::vec2(module, module)),
                    0.0,
                    egui::Color32::BLACK, // style-ok: QR codes are dark on light
                );
            }
        }
    }
    resp
}

/// One encoded code per pairing code, so a frame never encodes.
#[derive(Default, Debug)]
pub struct QrCache {
    key: Option<String>,
    image: Option<QrImage>,
    encodes: u32,
}

impl QrCache {
    /// The QR of `text`, encoded only when `text` changed.
    pub fn get(&mut self, text: &str) -> Option<&QrImage> {
        if self.key.as_deref() != Some(text) {
            self.key = Some(text.to_owned());
            self.image = encode(text);
            self.encodes += 1;
        }
        self.image.as_ref()
    }

    /// How often it encoded (tests).
    pub fn encodes(&self) -> u32 {
        self.encodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_url_has_code_only() {
        assert_eq!(
            pair_url("https://hub.local:7420/", "123456"),
            "https://hub.local:7420/pair?code=123456"
        );
    }

    #[test]
    fn encode_makes_a_small_version_with_finder_patterns() {
        let q = encode("https://192.168.1.212:7420/pair?code=123456").unwrap();
        // 44 bytes at level M: version 3 (29 modules) or 4 (33)
        assert!(q.size == 29 || q.size == 33, "{}", q.size);
        // the three finder patterns: dark 7×7 corners with a light ring inside
        for (ox, oy) in [(0, 0), (q.size - 7, 0), (0, q.size - 7)] {
            assert!(q.dark(ox, oy) && q.dark(ox + 6, oy + 6) && q.dark(ox + 3, oy + 3));
            assert!(!q.dark(ox + 1, oy + 1));
        }
    }

    #[test]
    fn qr_is_cached_per_code() {
        let mut c = QrCache::default();
        c.get("a");
        c.get("a");
        assert_eq!(c.encodes(), 1);
        c.get("b");
        assert_eq!(c.encodes(), 2);
    }
}
