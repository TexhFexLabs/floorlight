# Recipes

Each recipe starts with a failing test. Run the checks from `testing.md` before committing. Compiling examples for the extension traits: `docs/dev/extending.md`, `crates/ui/examples/custom_device_kind.rs`, `crates/ui/examples/custom_overlay.rs`, `crates/sources/examples/custom_source.rs`, `crates/house/examples/custom_importer.rs`.

## Add a device kind

A device kind decides how a bound entity looks in 3D, what a tap does, and its detail panel. Built-ins live in `crates/ui/src/devices/` (`light.rs`, `switch.rs`, `fan.rs`, `cover.rs`, `climate.rs`, `lock.rs`, `media.rs`, `contact.rs`, `trigger.rs`, `generic.rs`, …).

1. Test: a headless UI test in `crates/ui/tests/` (see `devices.rs`, `devices_p7.rs`, helpers in `tests/common/mod.rs`) that binds an entity, taps it and asserts the `ClientMsg::Command` sent (`drain(&server)`) and the panel's texts.
2. New file `crates/ui/src/devices/<kind>.rs` implementing `DeviceKind` (`crates/ui/src/devices/mod.rs`):
   - `id()` - stable string, also usable in a house file as `device: Some("<id>")`;
   - `matches(domain, state, object)`;
   - `visual(state) -> VisualState` - called every frame, must not allocate;
   - `on_tap(replica, id) -> Option<Command>` - return `Command::CallService { …, optimistic: Some(OptimisticPatch { … }) }` so the next frame already shows the result;
   - optional `requires_confirmation`, `tap_label` (a Fluent key), `tap_opens_panel`;
   - `panel(ui, ctx) -> Vec<Command>` - built from `ds::` widgets only; respect `ctx.enabled` (false while disconnected).
3. Register it in `DeviceRegistry::builtin()` (same file). Order matters: more specific kinds before general ones (`contact` before `onoff`); `generic` is the fallback.
4. Strings: add every key to `crates/ui/i18n/en/main.ftl` and `crates/ui/i18n/de/main.ftl`, use `i18n.t("key")`. Icons only via `ds::icon::Icon`.
5. If the kind needs data from HA that is not in entity states, that is a new message (below).
6. ADR 0011 defines the V1 device scope; a new domain is fine, a behaviour change of an existing kind may need an ADR.

## Add a client ↔ hub message

Example to follow end to end: `ClientMsg::GetDeviceControls` / `ServerMsg::DeviceControls` (grep both names).

1. **Protocol** (`crates/protocol/src/msg.rs`): append the new variant at the **end** of `ClientMsg` and/or `ServerMsg` (postcard is positional; never insert or reorder, never touch `Hello`). Add a round-trip test in the same file. Protocol compatibility: an older peer cannot decode an unknown variant. Since 1.0.0 the protocol is frozen, so agree with the maintainer whether this needs a `PROTOCOL_VERSION` bump (old clients then get a clear "update both" refusal) or another plan; changing an existing message always needs the bump.
2. **Roles** (`crates/hub/src/roles.rs`): add the variant to `allowed()` (viewer = read-only, controller = plus `Command`, admin = everything else) and to `request_name()` (stable kebab-case name). Both matches are exhaustive, so the compiler points you there. Extend the role tests in that file.
3. **Routing** (`crates/hub/src/fanout.rs`, `Fanout` handling of a client message):
   - state owned by the core → nothing to route; it reaches `Core::on_client` (`crates/core/src/core.rs`). Handle it there, push replies into `out`, return an `Upstream` if HA must be asked.
   - work for the host (files, settings, credentials, devices) → add an `AdminRequest` variant, map the message to it in the `admin` match, and handle it in `crates/app/src/io_thread.rs` (the `AdminRequest::…` match).
   - broadcast vs reply: the fanout sends core replies to the sender; broadcasting uses `Fanout::broadcast` (see how `QuickList` is sent).
4. **Replica** (`crates/core/src/replica.rs`): handle the new `ServerMsg` in the replica's match and store what the UI needs. The UI reads it from the replica only.
5. **UI** (`crates/ui/src/app/state.rs`): send with `end.send(ClientMsg::…)`; read the replica. The web client uses the same code.
6. Tests: protocol round trip, role test, core unit test, and a UI flow test or an `crates/app/tests/hub_*.rs` integration test with the mock HA.

## Add a setting

Pick where it lives first:

| Scope | Stored in | Code |
|---|---|---|
| Per device viewer preference (quality, markers, heatmap, motion, roof, …) | native `config.toml`, web `localStorage` (`k=v;k=v`) | `DevicePrefs` in `crates/ui/src/app/host.rs` (field, `Default`, `set()`, `to_pairs()`), `DeviceConfig::prefs`/`set_prefs` in `crates/app/src/config.rs`, `crates/web/src/host.rs` |
| Other per-device settings (role, hub address, language, kiosk, default view, keyboard) | same files | `DeviceSettings` in `crates/ui/src/app/settings.rs` |
| Hub-wide (theme mode, alerts, quick access, HA URL, port, web) | `hub.toml` on the core host | `HubConfig` in `crates/app/src/config.rs` (`settings()` builds, `apply()` accepts), `HubSettings` in `crates/protocol/src/msg.rs`, admin messages `GetHubSettings`/`SetHubSettings` |

Steps:
1. Test the parse/default/round-trip first (unknown keys and bad values keep their defaults; hand-edited files must be clamped, see `AlertsConfig::clamped`).
2. Add the field and its default; keep unknown keys (both files preserve them).
3. UI: the settings page is `crates/ui/src/panels/settings.rs` (tabs `Device`, `HomeAssistant`, `Hub`, `Devices`, `Bundle`, `Backups`; hub tab in `panels/hub_settings.rs`). Use `ds::widgets` (`Segmented`, `Switch`, `Slider`, …) and the dirty bar (`ds::surfaces::DirtyBar`). Add Fluent keys in both languages.
4. Hub-wide settings travel in `HubSettings`, which is part of the wire format: adding a field is a protocol change (see "Add a message" step 1).
5. Bundles (`.floorlight`) export `config.toml` and `hub.toml` whole, so a new key is backed up automatically.

## Add a theme

- **User theme (no code):** a TOML file in `<config>/themes/*.toml` (Linux/macOS `~/.config/floorlight/themes/`), or Settings → import theme (admin, `ClientMsg::ImportTheme`). Format: `docs/guide/hub-and-web.md`, examples in `crates/app/themes/`. Max 64 KiB (`THEME_MAX_BYTES`). A broken user theme never stops the hub.
- **Built-in theme:** add `crates/app/themes/<slug>.toml` (keys: `name`, `dark`, `[colors]` with sRGB hex; the first nine colour keys `background wall floor block edge accent text panel warn` are the core set, the rest are derived when missing), add it to `BUILTINS` in `crates/app/src/themes.rs` (keep Obsidian and Papier first: they are the dark/light defaults), adjust the array length. Themes v2 rules: ADR 0041. Check contrast in the component gallery (`floorlight --gallery`). Changing the set of built-ins is an owner-level design decision (ADR 0041) - ask first.
- Renamed or removed built-ins need an entry in `RENAMED` (same file) so stored settings still resolve.

## Add an icon

Put a 24 × 24 stroke SVG into `crates/ui/assets/icons/` (Lucide, unmodified, or our own; note the source in `crates/ui/assets/icons/README.md`), run `cargo xtask icons`, commit the SVG and the regenerated `crates/ui/src/ds/icons_gen.rs`. Use it as `ds::icon::Icon::<Name>`. Never use emoji or Unicode symbols as icons.

## Add a UI string

Add the key to both `crates/ui/i18n/en/main.ftl` and `crates/ui/i18n/de/main.ftl`, use `i18n.t("key")`; counts use Fluent selectors. `cargo xtask i18n-check` verifies same keys in both files, every key used exists, and no user-facing literal is passed to egui (`// i18n-ok: <reason>` for real exceptions).

## Add an importer or a data source

- Importer: implement `Importer` in `floorlight-house`, behind a cargo feature if native-only (like `import-sh3d`); validate with `floorlight_house::model::validate`; bound the input size (`ImportError::TooLarge`); register it in `crates/app/src/import.rs` (app, CLI `floorlight import`, import dialog).
- Data source: implement `DataSource` in `floorlight-sources`; parsing stays in the crate (sans-io), the HTTP request happens in `crates/app/src/history_host.rs`.

## Change the house file format

Bump `SCHEMA_VERSION` in `crates/house/src/model.rs`, add the step to `migrate`, keep old files loading (tests with the previous format), update `examples/houses/` and `docs/guide/first-house.md`. Migrations back the file up first.

## Where to change what

| I want to change… | Look in |
|---|---|
| How an entity looks/taps/its panel | `crates/ui/src/devices/` |
| Floating cards/badges over the house | `crates/ui/src/overlay/` (`OverlaySet::from_house_with_dashboards`) |
| Dashboards | `crates/ui/src/dashboard/`, `crates/protocol/src/dash.rs` |
| Media pill, quick access bar | `crates/ui/src/media_bar.rs`, `crates/ui/src/quick_bar.rs`, ADR 0047 |
| Alerts | rules `crates/core/src/alerts.rs`, host `crates/app/src/alerts_host.rs`, UI `crates/ui/src/alerts_ui.rs`, ADR 0043 |
| Editor | `crates/ui/src/editor/`, edit operations `crates/house/src/edit.rs` |
| Furniture shapes and presets | `crates/house/src/shapes.rs`, `crates/house/src/presets.rs`, ADR 0046 |
| Walls, openings, rooms, roof meshes | `crates/house/src/{walls,openings,rooms,roof,mesh}.rs` |
| Shaders, glow, shadows, quality | `crates/render/src/` |
| Kiosk idle/night, touch lock, on-screen keyboard | `crates/ui/src/kiosk.rs`, `crates/ui/src/osk.rs`, `crates/app/src/backlight.rs`, `crates/app/src/touch_lock.rs` |
| Pairing, tokens, TLS, HTTP routes | `crates/hub/src/pairing.rs`, `registry.rs`, `server/` |
| Who may send what | `crates/hub/src/roles.rs` |
| HA connection and login | `crates/ha/src/`, `crates/app/src/ha_auth.rs`, `credentials.rs` |
| Add-on mode | `crates/app/src/addon.rs`, `crates/hub/src/server/ingress.rs`, `deploy/addon/` |
| CLI flags | `crates/app/src/args.rs` |
| Config files and paths | `crates/app/src/config.rs`, `crates/app/src/paths.rs` |
| Backups and bundles | `crates/app/src/bundle.rs`, `crates/house/src/io.rs` |
| Web client host | `crates/web/src/` |
| UI building blocks, tokens, motion | `crates/ui/src/ds/` |
