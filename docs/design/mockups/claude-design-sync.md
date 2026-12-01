repo: TexhFexLabs/floorlight
branch: main

## Last sync
date: 2026-11-30T09:18:33Z

### Updated in this project
- Redesign aller UI-Flächen (3D-Ansicht, Detailpanel, Dashboard, Einstellungen, Koppeln) im schwarzen Stil
- 6 Theme-Vorschläge als TOML im bestehenden Format + optionale neue Felder

## Screen map
| Screen | Repo files |
|---|---|
| Floorlight 3D | crates/ui/src/app/shell.rs, crates/ui/src/panel.rs, crates/ui/src/devices/light.rs, crates/ui/src/chrome.rs, crates/ui/src/overlay/ |
| Floorlight Dashboard | crates/ui/src/dashboard/mod.rs, crates/ui/src/dashboard/tiles.rs |
| Floorlight Einstellungen | crates/ui/src/panels/settings.rs, crates/ui/src/panels/hub_settings.rs, crates/ui/src/panels/devices.rs |
| Floorlight Koppeln | crates/hub/web/pair.html, crates/ui/src/panels/pairing.rs, crates/ui/src/hud.rs |
| Floorlight Themes | crates/app/themes/*.toml, crates/ui/src/ds/tokens.rs, crates/ui/src/app/theme.rs |
| Texte | crates/ui/i18n/de/main.ftl |
