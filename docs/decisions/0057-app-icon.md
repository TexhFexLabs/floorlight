# 0057. App icon and brand assets
- Status: Accepted (owner decisions 1–4 of the phase 10 design, 2026-12-05: concept C → C3 → V2, the box moved +7 units down)
- Date: 2026-12-05
- Decided by: Owner (the artwork); Claude (small master, platform variants, file set, generator)

## Context
Up to 1.1 floorlight shipped placeholder icons (PWA 192/512, add-on `icon.png`/`logo.png`) and no macOS icon. 1.2.0 gets a real icon, designed with the owner in the chat: an isometric open box with low walls and the lit floor visible inside, on a dark rounded tile (`docs/design/v1.2/floorlight-icon.svg`).

## Decision
- [O] **Artwork**: the V2 (+7) master, now `assets/brand/floorlight-icon.svg` (100 × 100 units, tile corner radius 23).
- [C] **Small master** `assets/brand/floorlight-icon-small.svg` for 16 and 32 px: same box without the inner corner and floor lines, edge stroke 5 instead of 2.6, flat warm interior, no halo. At 16 px the thin lines of the main master blur into grey.
- [C] **Generated, never hand-exported**: `cargo xtask brand` renders every file; `cargo xtask brand --check` (in CI, clippy job) fails when a committed file no longer matches its master (per-channel tolerance 3, so float rounding on another CPU does not fail).
- [C] **Files**
  - `assets/brand/png/floorlight-{16,32}.png` (small master), `-{48,64,128,256,512,1024}.png` (main master): Linux icons and docs;
  - `assets/brand/floorlight.icns`: on Apple's icon grid (the tile is 824 of 1024 px, centred, transparent margin), so it has the size of every other Dock icon; 16/32 px entries from the small master;
  - PWA `crates/hub/web/icons/icon-192.png`, `icon-512.png`, `icon-maskable-512.png` (square corners; the box already sits inside the 80 % safe circle, so no rescaling), `favicon.png` (32, small master);
  - add-on `deploy/addon/repo/floorlight/icon.png` (128) and `logo.png` (250).
- [O] The HA sidebar entry stays an `mdi:` icon (`panel_icon`; HA does not accept images there) and changes from `mdi:floor-plan` to **`mdi:cube-outline`**, which matches the box (owner at the P10.7.1 preview, 2026-12-06).
- [O] P10.7.1 preview (2026-12-06): the small master and the Apple-grid margin of the `.icns` stay as proposed.
- [C] **Packages** (P10.7.2): `floorlight.app` has `Contents/Resources/floorlight.icns` and `CFBundleIconFile`; the `.deb` installs `packaging/linux/floorlight.desktop` and the 256 px icon into `hicolor`, the tarball carries both under `packaging/linux/`; the web manifest lists the maskable icon; `index.html` and `demo.html` link `favicon.png`.
- [C] **Rail logo** (`fl-cube.svg`, P10.7.2): a line drawing of the open box on the 24-unit grid of the icon set: outline, front rim, front edge, and the inner back edge. No floor lines: at rail size they blur into a spot (P10.7.2 preview, variant B).

## Rationale
- One script from two masters keeps every size consistent and makes an artwork change one edit plus `cargo xtask brand`.
- The Apple grid margin is what macOS expects since Big Sur; a full-bleed tile would look larger than its neighbours in the Dock.

## Consequences
- New dev-only dependency `resvg` in `xtask` (ADR 0031 addendum 24).
- Changing a master without running `cargo xtask brand` fails CI.
