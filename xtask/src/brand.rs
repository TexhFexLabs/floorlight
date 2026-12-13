//! `cargo xtask brand [--check]` (P10.7.1, ADR 0057): renders the icon masters in
//! `assets/brand/` into every PNG the packages ship, plus the macOS `.icns`.
//! `--check` fails when a committed file no longer matches its master.

use std::path::Path;

use resvg::{tiny_skia, usvg};

/// The main icon master (100 × 100 units), used from 48 px up.
pub const MAIN_MASTER: &str = "assets/brand/floorlight-icon.svg";
/// The simplified master for 16 and 32 px: no inner lines, thicker edges.
pub const SMALL_MASTER: &str = "assets/brand/floorlight-icon-small.svg";
/// The macOS icon file, built from [`ICNS_ENTRIES`].
pub const ICNS: &str = "assets/brand/floorlight.icns";

/// Largest per-channel difference `--check` accepts, so float rounding on another CPU
/// does not fail CI while a changed master still does.
const TOLERANCE: u8 = 3;

/// Which artwork a file is rendered from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The main master as drawn: the rounded tile fills the canvas.
    Main,
    /// The small master as drawn.
    Small,
    /// The main master with square corners (PWA `maskable`: the platform cuts its own
    /// shape; the box already sits inside the 80 % safe circle).
    Maskable,
    /// The main master on Apple's icon grid: the tile is 824 of 1024 px, centred, with a
    /// transparent margin, like every other Dock icon.
    MacOs,
    /// The small master on Apple's icon grid.
    MacOsSmall,
}

/// One generated file.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub path: &'static str,
    pub source: Source,
    pub size: u32,
    /// Written as 8-bit RGB without an alpha channel, flattened on black (the App Store
    /// refuses an app icon with alpha; owner decision E10, 2026-12-13).
    pub opaque: bool,
}

impl Target {
    pub const fn png(path: &'static str, source: Source, size: u32) -> Self {
        Self {
            path,
            source,
            size,
            opaque: false,
        }
    }

    /// Like [`Target::png`], without an alpha channel.
    pub const fn opaque_png(path: &'static str, source: Source, size: u32) -> Self {
        Self {
            path,
            source,
            size,
            opaque: true,
        }
    }
}

/// Every PNG `cargo xtask brand` writes.
pub const TARGETS: &[Target] = &[
    Target::png("assets/brand/png/floorlight-16.png", Source::Small, 16),
    Target::png("assets/brand/png/floorlight-32.png", Source::Small, 32),
    Target::png("assets/brand/png/floorlight-48.png", Source::Main, 48),
    Target::png("assets/brand/png/floorlight-64.png", Source::Main, 64),
    Target::png("assets/brand/png/floorlight-128.png", Source::Main, 128),
    Target::png("assets/brand/png/floorlight-256.png", Source::Main, 256),
    Target::png("assets/brand/png/floorlight-512.png", Source::Main, 512),
    Target::png("assets/brand/png/floorlight-1024.png", Source::Main, 1024),
    Target::png("crates/hub/web/icons/icon-192.png", Source::Main, 192),
    Target::png("crates/hub/web/icons/icon-512.png", Source::Main, 512),
    Target::png(
        "crates/hub/web/icons/icon-maskable-512.png",
        Source::Maskable,
        512,
    ),
    Target::png("crates/hub/web/icons/favicon.png", Source::Small, 32),
    Target::png("packaging/linux/floorlight.png", Source::Main, 256),
    Target::png("deploy/addon/repo/floorlight/icon.png", Source::Main, 128),
    Target::png("deploy/addon/repo/floorlight/logo.png", Source::Main, 250),
    // iOS masks the icon itself and wants it opaque and square, with no alpha channel at
    // all (ADR 0071; App Store rule)
    Target::opaque_png(
        "ios/Floorlight/Assets.xcassets/AppIcon.appiconset/floorlight-1024.png",
        Source::Maskable,
        1024,
    ),
];

/// The `.icns` entries: OSType and pixel size (PNG payloads, macOS 10.7+).
pub const ICNS_ENTRIES: &[([u8; 4], Source, u32)] = &[
    (*b"icp4", Source::MacOsSmall, 16),
    (*b"icp5", Source::MacOsSmall, 32),
    (*b"ic11", Source::MacOsSmall, 32),
    (*b"ic12", Source::MacOs, 64),
    (*b"ic07", Source::MacOs, 128),
    (*b"ic08", Source::MacOs, 256),
    (*b"ic13", Source::MacOs, 256),
    (*b"ic09", Source::MacOs, 512),
    (*b"ic14", Source::MacOs, 512),
    (*b"ic10", Source::MacOs, 1024),
];

/// `cargo xtask brand [--check]`.
pub fn run(root: &Path, mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let check = match args.next().as_deref() {
        None => false,
        Some("--check") => true,
        Some(other) => return Err(format!("unknown flag `{other}` (brand [--check])")),
    };
    run_targets(root, TARGETS, check)?;
    run_icns(root, check)?;
    println!(
        "{}",
        if check {
            "brand assets up to date"
        } else {
            "brand assets written"
        }
    );
    Ok(())
}

/// Renders (or with `check`, compares) every target in `targets`. A check reports
/// every stale or missing file at once.
pub fn run_targets(root: &Path, targets: &[Target], check: bool) -> Result<(), String> {
    let masters = Masters::load(root)?;
    let mut stale = Vec::new();
    for t in targets {
        let mut pixmap = render(&masters.svg(t.source)?, t.size)?;
        if t.opaque {
            flatten(&mut pixmap);
        }
        let out = root.join(t.path);
        if check {
            if !png_matches(&out, &pixmap) || (t.opaque && !is_rgb_png(&out)) {
                stale.push(t.path);
            }
        } else if t.opaque {
            write(&out, &encode_rgb_png(&pixmap)?)?;
        } else {
            write(&out, &pixmap.encode_png().map_err(|e| e.to_string())?)?;
        }
    }
    stale_result(&stale)
}

fn run_icns(root: &Path, check: bool) -> Result<(), String> {
    let masters = Masters::load(root)?;
    let mut entries = Vec::with_capacity(ICNS_ENTRIES.len());
    for &(kind, source, size) in ICNS_ENTRIES {
        entries.push((kind, render(&masters.svg(source)?, size)?));
    }
    let out = root.join(ICNS);
    if check {
        let ok = std::fs::read(&out)
            .ok()
            .and_then(|b| read_icns(&b).ok())
            .is_some_and(|have| {
                have.len() == entries.len()
                    && have.iter().zip(&entries).all(|((hk, png), (k, want))| {
                        hk == k
                            && tiny_skia::Pixmap::decode_png(png)
                                .is_ok_and(|p| pixmaps_close(&p, want))
                    })
            });
        return stale_result(if ok { &[] } else { &[ICNS] });
    }
    let mut pngs = Vec::with_capacity(entries.len());
    for (kind, p) in &entries {
        pngs.push((*kind, p.encode_png().map_err(|e| e.to_string())?));
    }
    write(&out, &write_icns(&pngs))
}

fn stale_result(stale: &[&str]) -> Result<(), String> {
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "stale brand assets: {} (run `cargo xtask brand`)",
            stale.join(", ")
        ))
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

struct Masters {
    main: String,
    small: String,
}

impl Masters {
    fn load(root: &Path) -> Result<Self, String> {
        let read =
            |rel: &str| std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"));
        Ok(Self {
            main: read(MAIN_MASTER)?,
            small: read(SMALL_MASTER)?,
        })
    }

    /// The SVG text for `source`: a master as is, or a master rewritten for a platform.
    fn svg(&self, source: Source) -> Result<String, String> {
        match source {
            Source::Main => Ok(self.main.clone()),
            Source::Small => Ok(self.small.clone()),
            Source::Maskable => square_corners(&self.main),
            Source::MacOs => apple_grid(&self.main),
            Source::MacOsSmall => apple_grid(&self.small),
        }
    }
}

/// The tile's corner radius attribute in both masters.
const TILE_RADIUS: &str = r#"rx="23""#;

/// The master with a square tile, for maskable icons.
pub fn square_corners(svg: &str) -> Result<String, String> {
    if svg.matches(TILE_RADIUS).count() != 1 {
        return Err(format!(
            "the master needs exactly one tile with {TILE_RADIUS} for the maskable icon"
        ));
    }
    Ok(svg.replacen(TILE_RADIUS, r#"rx="0""#, 1))
}

/// The master's content scaled onto Apple's 1024 grid: the 824 px tile centred with a
/// 100 px margin (in 100-unit space: scale 824/1024, offset 100/1024 × 100).
pub fn apple_grid(svg: &str) -> Result<String, String> {
    let open_end = svg
        .find("<svg")
        .and_then(|s| svg[s..].find('>').map(|e| s + e + 1))
        .ok_or("the master has no <svg> element")?;
    let close = svg.rfind("</svg>").ok_or("the master has no </svg>")?;
    Ok(format!(
        "{}<g transform=\"translate(9.765625 9.765625) scale(0.8046875)\">{}</g></svg>",
        &svg[..open_end],
        &svg[open_end..close]
    ))
}

/// Renders `svg` (any viewBox) into a `size` × `size` pixmap.
pub fn render(svg: &str, size: u32) -> Result<tiny_skia::Pixmap, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).ok_or("icon size must not be 0")?;
    let view = tree.size();
    let transform =
        tiny_skia::Transform::from_scale(size as f32 / view.width(), size as f32 / view.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}

/// Composites the (premultiplied) pixmap on black: the colour channels stay as they are,
/// alpha becomes 255.
pub fn flatten(pixmap: &mut tiny_skia::Pixmap) {
    for px in pixmap.data_mut().as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
}

/// An 8-bit RGB PNG of an opaque pixmap (its alpha is dropped).
pub fn encode_rgb_png(pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| [px[0], px[1], px[2]])
        .collect();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, pixmap.width(), pixmap.height());
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Best);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&rgb).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Whether the PNG at `path` is 8-bit RGB (no alpha channel, no palette).
fn is_rgb_png(path: &Path) -> bool {
    std::fs::File::open(path).ok().is_some_and(|f| {
        png::Decoder::new(std::io::BufReader::new(f))
            .read_info()
            .is_ok_and(|r| {
                let i = r.info();
                i.color_type == png::ColorType::Rgb && i.bit_depth == png::BitDepth::Eight
            })
    })
}

fn png_matches(path: &Path, want: &tiny_skia::Pixmap) -> bool {
    tiny_skia::Pixmap::load_png(path).is_ok_and(|have| pixmaps_close(&have, want))
}

fn pixmaps_close(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap) -> bool {
    a.width() == b.width()
        && a.height() == b.height()
        && a.data()
            .iter()
            .zip(b.data())
            .all(|(x, y)| x.abs_diff(*y) <= TOLERANCE)
}

/// One `.icns` entry: its OSType and PNG bytes.
pub type IcnsEntry = ([u8; 4], Vec<u8>);

/// An `.icns` file: `icns` + total length, then per entry its OSType, length (header
/// included) and PNG bytes, all lengths big-endian.
pub fn write_icns(entries: &[IcnsEntry]) -> Vec<u8> {
    let total = 8 + entries.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&be_len(total));
    for (kind, data) in entries {
        out.extend_from_slice(kind);
        out.extend_from_slice(&be_len(8 + data.len()));
        out.extend_from_slice(data);
    }
    out
}

fn be_len(n: usize) -> [u8; 4] {
    // icon files stay far below 4 GiB; saturate rather than wrap if one ever did not
    u32::try_from(n).unwrap_or(u32::MAX).to_be_bytes()
}

/// The entries of an `.icns` file written by [`write_icns`].
pub fn read_icns(bytes: &[u8]) -> Result<Vec<IcnsEntry>, String> {
    let header = |at: usize| -> Option<([u8; 4], usize)> {
        let h = bytes.get(at..at + 8)?;
        let kind = h[..4].try_into().ok()?;
        let len = u32::from_be_bytes(h[4..].try_into().ok()?) as usize;
        Some((kind, len))
    };
    match header(0) {
        Some((kind, len)) if &kind == b"icns" && len == bytes.len() => {}
        _ => return Err("not an icns file".into()),
    }
    let mut entries = Vec::new();
    let mut at = 8;
    while at < bytes.len() {
        let (kind, len) = header(at).ok_or("truncated icns entry")?;
        let data = bytes
            .get(at + 8..at + len)
            .filter(|_| len >= 8)
            .ok_or("bad icns entry length")?;
        entries.push((kind, data.to_vec()));
        at += len;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" rx="23" fill="#123456"/><circle cx="50" cy="50" r="20" fill="#ffd18a"/></svg>"##;
    const SMALL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" rx="23" fill="#123456"/></svg>"##;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("floorlight-brand-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets/brand")).unwrap();
        std::fs::write(root.join(MAIN_MASTER), MAIN).unwrap();
        std::fs::write(root.join(SMALL_MASTER), SMALL).unwrap();
        root
    }

    const TARGETS: &[Target] = &[
        Target::png("out/a-16.png", Source::Small, 16),
        Target::png("out/a-48.png", Source::Main, 48),
        Target::png("out/mask-48.png", Source::Maskable, 48),
    ];

    #[test]
    fn brand_check_detects_stale_png() {
        let root = temp_root("stale");
        run_targets(&root, TARGETS, false).unwrap();
        run_targets(&root, TARGETS, true).expect("fresh output passes the check");

        let other = render(SMALL, 48).unwrap();
        std::fs::write(root.join("out/a-48.png"), other.encode_png().unwrap()).unwrap();
        let err = run_targets(&root, TARGETS, true).unwrap_err();
        assert!(err.contains("out/a-48.png"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Owner decision E10: the iOS icon has no alpha channel; a transparent corner of the
    /// master becomes black, `--check` accepts the file and refuses an RGBA one.
    #[test]
    fn opaque_targets_are_rgb_without_alpha() {
        let root = temp_root("opaque");
        let targets = [Target::opaque_png("out/ios.png", Source::Main, 48)];
        run_targets(&root, &targets, false).unwrap();
        let path = root.join("out/ios.png");
        let reader =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
                .read_info()
                .unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        let back = tiny_skia::Pixmap::load_png(&path).unwrap();
        let corner = back.pixel(0, 0).unwrap();
        assert_eq!(
            (corner.red(), corner.green(), corner.blue(), corner.alpha()),
            (0, 0, 0, 255)
        );
        run_targets(&root, &targets, true).expect("fresh output passes the check");
        // the same picture with alpha is stale
        let mut rgba = render(MAIN, 48).unwrap();
        flatten(&mut rgba);
        std::fs::write(&path, rgba.encode_png().unwrap()).unwrap();
        assert!(run_targets(&root, &targets, true).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_ios_icon_is_an_opaque_target() {
        let ios = super::TARGETS
            .iter()
            .find(|t| t.path.contains("AppIcon.appiconset"))
            .expect("the iOS icon is generated");
        assert!(ios.opaque && ios.source == Source::Maskable);
        assert_eq!(super::TARGETS.iter().filter(|t| t.opaque).count(), 1);
    }

    #[test]
    fn brand_check_detects_missing_file() {
        let root = temp_root("missing");
        let err = run_targets(&root, TARGETS, true).unwrap_err();
        assert!(err.contains("out/a-16.png"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn icns_round_trips_its_entries() {
        let entries = vec![(*b"ic07", vec![1, 2, 3]), (*b"ic10", vec![9; 20])];
        let bytes = write_icns(&entries);
        assert_eq!(&bytes[..4], b"icns");
        assert_eq!(u32::from_be_bytes(bytes[4..8].try_into().unwrap()), 47);
        assert_eq!(read_icns(&bytes).unwrap(), entries);
    }

    #[test]
    fn icns_reader_rejects_a_truncated_file() {
        let bytes = write_icns(&[(*b"ic07", vec![1, 2, 3])]);
        assert!(read_icns(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn maskable_icon_fills_the_corners() {
        let rounded = render(MAIN, 48).unwrap();
        let square = render(&square_corners(MAIN).unwrap(), 48).unwrap();
        assert_eq!(rounded.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(square.pixel(0, 0).unwrap().alpha(), 255);
    }

    #[test]
    fn apple_grid_leaves_a_transparent_margin() {
        let p = render(&apple_grid(MAIN).unwrap(), 1024).unwrap();
        // the tile spans 100..924; outside it is empty, its centre is filled
        assert_eq!(p.pixel(60, 512).unwrap().alpha(), 0);
        assert_eq!(p.pixel(140, 512).unwrap().alpha(), 255);
        assert_eq!(p.pixel(512, 512).unwrap().alpha(), 255);
    }

    #[test]
    fn real_masters_render() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let m = Masters::load(&root).unwrap();
        for s in [Source::Main, Source::Small, Source::Maskable, Source::MacOs] {
            let p = render(&m.svg(s).unwrap(), 64).unwrap();
            assert!(p.pixel(32, 40).unwrap().alpha() > 0, "{s:?}");
        }
    }
}
