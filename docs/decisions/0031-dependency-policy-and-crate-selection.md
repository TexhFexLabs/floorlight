# 0031. Dependency policy and crate selection
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Claude (lead dev, open to objection)

## Context
- floorlight must stay small (≤ 40 MB binary), build for wasm32 and aarch64, and avoid abandoned crates.
- wgpu releases majors every 3–4 months.
- Crate research was done on crates.io on 2026-11-28.

## Options considered
- `earcutr` vs **`earcut` 0.4** (chosen): earcutr is archived.
- `directories` 6 vs **`etcetera` 0.11** (chosen): directories shows low activity.
- `reqwest` 0.13 vs **`ureq` 3** on a blocking worker (chosen): fewer dependencies.
- `spa` / `sun` vs **`solar-positioning` 0.8** (chosen): the others are dormant.
- A chart crate vs **the egui painter** (chosen; see 0023).

## Decision
- Policy: only widely used, maintained crates, with minimal features. Versions are pinned in the workspace. `cargo deny` runs in CI.
- Selected:

  | Area | Crates |
  |---|---|
  | GPU / window / UI | `wgpu` 30, `winit` 0.30, `egui` / `egui-wgpu` / `egui-winit` 0.37, `glam` 0.34 |
  | Async / net | `tokio` 1 (current_thread), `tokio-tungstenite` 0.30, `rustls` 0.23 + `rustls-platform-verifier` 0.7, `ureq` 3, `axum` (hub) |
  | Data | `serde`, `serde_json`, `ron` 0.12, `toml` 1, `postcard` |
  | Infra | `tracing`, `thiserror` 2, `anyhow` (binaries only), `etcetera` 0.11, `keyring` 4 (feature) |
  | Geometry | `earcut` 0.4, `i_overlay` 9 (pinned), `spade` 2 if constrained triangulation is needed |
  | Sun | `solar-positioning` 0.8 (pinned; the API can break in minor versions) |
  | i18n | `fluent-bundle` 0.16 |
  | Import | `zip`, `roxmltree` 0.21; later `openusd` 0.9 (MSRV 1.96) |
  | Test | `insta`, `proptest`, `criterion`, `dhat` (dormant but works), `image` |
  | Packaging | `cargo-deb`, `cargo-dist` (phase 7+) |

## Rationale
egui 0.37 pins wgpu ^30 and winit ^0.30.13, so the GPU stack moves as one unit.

## Consequences
- GPU stack upgrades are deliberate, once per release (risk: winit 0.31 is coming).
- `postcard` follows from the hub protocol decision (Round 13, see 0033).
- [C] Versions checked on 2026-11-28: `axum` 0.8.9, `postcard` 1.2.0, `zip` 9.9.0 (pinned, because majors come often).

## Addendum 1 (2026-11-28, phase 1 plan) [C]
Phase 1 adds these crates beyond SPEC §14:
- `bytemuck`: already a transitive wgpu dependency; used directly for GPU instance structs.
- `pollster` (dev-only): blocks on async wgpu setup in headless tests.

Decisions to avoid new dependencies:
- No `clap`: the CLI uses a hand-rolled parser for a handful of flags.
- No `rand`: backoff jitter uses a seeded xorshift.
- No `libc`: RSS comes from `/proc` on Linux and `ps` on macOS.
- `i_overlay` is deferred: the wall miter algorithm avoids polygon booleans, and the crate is added only if that proves insufficient.

Planned for later phases, each needing its own addendum when added: `rfd` (file dialog, P2.4.2), `rcgen` (hub certificate, P3.1.3), `sha2` (token hashing, P3.1.2).

## Addendum 2 (2026-11-28, phase 1 execution) [C]
Decided by Claude on the owner's delegation ("decide what is best", 2026-11-28). Two crates become direct dependencies. Both are already in the dependency tree through crates from SPEC §14, so nothing new is compiled:

| Crate | Used by | Why | Features |
|---|---|---|---|
| `futures-util` 0.3 | `floorlight-ha` (feature `tokio`), `floorlight-app` | `tokio-tungstenite` exposes its socket only through the `futures` `Stream` / `Sink` traits; `.next()` / `.send()` need them in scope (P1.4.4). | `default-features = false`, `sink`, `std` |
| `unic-langid` 0.9 | `floorlight-ui` | `fluent-bundle` takes `unic_langid::LanguageIdentifier` in its public API but does not re-export it (P1.6.7). | default features off |

Options rejected:
- `futures-core` + `futures-sink` with manual `poll_fn` calls: the same tree, more boilerplate.
- Blocking `tungstenite` with a read timeout on the I/O thread: polling costs idle CPU (budget < 2 %) and latency.
- `FluentBundle::default()` with an undetermined locale: plural rules and number formatting would not follow German and English.

The crates are added to `[workspace.dependencies]` (pinned to the version already in `Cargo.lock`) by the PRs of P1.4.4 and P1.6.7.

## Addendum 3 (2026-11-28, P1.4.4) [C]
Decided by Claude on the owner's delegation. The native HA transport (`floorlight-ha`, feature `tokio`) turns on TLS for the first time. `rustls` 0.23, `rustls-platform-verifier` 0.7, `tokio-tungstenite` 0.30 and `futures-util` 0.3 (addendum 2) are already approved; this addendum fixes how they are configured and records what they pull in.

| Choice | Decision | Why |
|---|---|---|
| rustls crypto provider | `ring` (feature `ring`, `default-features = false`, plus `std`, `tls12`) | `aws-lc-rs` (the rustls default) needs CMake and NASM-style tooling for cross-builds and is much larger. `ring` builds with `cc` only, cross-compiles to aarch64 cleanly and is enough for TLS 1.2/1.3 client use. Licence `Apache-2.0 AND ISC`, both allowed in `deny.toml`. |
| tokio-tungstenite TLS | feature `__rustls-tls` (not `rustls-tls-native-roots` / `-webpki-roots`) | It only adds `Connector::Rustls(Arc<ClientConfig>)`, so floorlight passes its own config with the platform verifier and the optional custom CA (SPEC §9). The public root features would pull `rustls-native-certs` or `webpki-roots` that we would not use. The feature name is semver-unstable upstream; the crate is pinned with `=0.30.0`, so an upgrade is a deliberate step. |
| PEM parsing for the custom CA | `rustls::pki_types::pem::PemObject` (re-exported by rustls) | No `rustls-pemfile` needed. |

`deny.toml` gets one licence exception: `webpki-root-certs` (Mozilla's root store as data, `CDLA-Permissive-2.0`). The platform verifier uses it only on wasm targets; `cargo deny` sees it because it checks all targets.

New transitive crates: `ring`, `rustls-webpki`, `tokio-rustls`, `rustls-pki-types`, `untrusted`, and the platform verifier's OS backends (`security-framework` / `core-foundation` on macOS, `rustls-native-certs` + `rustls-webpki` on Linux).

Options rejected:
- `aws-lc-rs`: heavier build, harder aarch64 cross-build, no feature floorlight needs.
- Wrapping a `TcpStream` with `tokio-rustls` by hand and calling `client_async`: same crates, but `tokio-rustls` would become a direct dependency and the code longer.
- `native-tls`: OpenSSL on Linux, against the rustls decision in SPEC §14.

## Addendum 4 (2026-11-28, P1.6.1) [C]
Decided by Claude on the owner's delegation.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `tracing-subscriber` 0.3 (pinned `=0.3.20`) | `floorlight-app` (binary only) | `tracing` alone prints nothing; the app needs one subscriber that writes log lines to stderr (journald picks them up under systemd). | `default-features = false`, `fmt`, `std`, `ansi` |

The level comes from `FLOORLIGHT_LOG` (`error`…`trace`, default `info`), so the `env-filter` feature and its `regex` dependency are not needed. New transitive crates: `sharded-slab`, `thread_local`, `nu-ansi-term`.

Also first used in P1.6.1, already in SPEC §14: `winit` 0.30 with features `rwh_06`, `x11`, `wayland`, `wayland-dlopen`, `wayland-csd-adwaita-notitle` (client-side decorations without a font stack), and `wgpu` directly in `floorlight-app` for the surface.

P1.6.7 adds `egui`, `egui-wgpu` and `egui-winit` 0.37 (SPEC §14) to the build for the first time:
- `egui` with only `default_fonts`; `egui-wgpu` with default features off (no `winit` helper, no WebGL); `egui-winit` with only `wayland` and `x11` (no `clipboard`, `links` or `accesskit` until a text field or link needs them).
- `deny.toml` gets a licence exception for `epaint_default_fonts` (`OFL-1.1`, `Ubuntu-font-1.0`): egui's bundled fonts, freely redistributable, needed to draw any text. Replacing them with a theme font is a phase 5 option (P5.3.1).
- `fluent-bundle` 0.16 and `unic-langid` 0.9 (addendum 2) with default features off.

Rejected: `env_logger` + `tracing-log` (two crates for the same job); writing a custom `tracing::Subscriber` (more code than the dependency saves).

## Addendum 5 (2026-11-28, P2.1.6) [C]
Decided by Claude on the owner's delegation. No new crate enters `Cargo.lock`.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `rustls` 0.23 (already pinned in the workspace, addendum 3) | `floorlight-testkit` (dev only) | The mock Home Assistant serves `wss://` so TLS with a custom CA is tested end to end (phase 1 review M4). | `std`, `ring`, `tls12` (the same set `floorlight-ha` uses) |

The test certificates are created at test time with the `openssl` command (a 30-day CA and a `localhost` leaf in a temp directory). Nothing key-like is checked in, and the certificates never expire in the repo. Checked-in 100-year certificates were rejected because the macOS platform verifier refuses TLS server certificates valid for more than 825 days, even under a custom root. `rcgen` was rejected as a new dependency for a test-only job the `openssl` command (present on every CI image and dev machine) already does.

## Addendum 6 (2026-11-28, P2.2.9) [C]
Decided by Claude on the owner's delegation. No new crate enters `Cargo.lock`.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `ring` 0.17 (pinned `=0.17.14`, the version rustls already pulls in) | `floorlight-app` | SHA-256 and the system random generator for the salted touch-editor PIN hash (`sha256$<salt>$<hash>` in `config.toml`). | `default-features = false` |

Rejected: `sha2` + `getrandom` (two crates for what `ring` in the tree already does). A memory-hard hash (argon2) was considered and rejected: the PIN is a local convenience lock on a device that is already paired as `admin` (ADR 0015), not a credential, and argon2 would add a new crate.

## Addendum 7 (2026-11-29, P2.4.1) [C]
Decided by Claude on the owner's delegation. Both crates are listed in SPEC §14 for the Sweet Home 3D import; this addendum records the pins and features.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `zip` 9 (pinned `=9.9.0`, MSRV 1.89) | `floorlight-house`, feature `import-sh3d` (native only); dev-dependency for the test fixture | `.sh3` files are zip archives | `default-features = false`, `deflate-flate2-zlib-rs` (inflate in pure Rust; no AES, bzip2, lzma, zstd or time) |
| `roxmltree` 0.21 (pinned `=0.21.2`) | `floorlight-house`, feature `import-sh3d` | reads `Home.xml` (read-only DOM, no unsafe) | `default-features = false`, `std` |

New in `Cargo.lock`: `zip`, `roxmltree`, and zip's own dependencies `typed-path`, `constant_time_eq`, `zeroize_derive` and `nix` (Unix file modes); `flate2`, `zlib-rs` and `crc32fast` were already in the tree. All pass `cargo deny`. The test fixture is written into an in-memory zip by the tests themselves, so no binary file is checked in.

## Addendum 8 (2026-11-29, P2.4.2) [C]
Decided by Claude on the owner's delegation.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `rfd` 0.18 (pinned `=0.18.0`, MSRV 1.92) | `floorlight-app`, feature `file-dialog` (default on) | the native "open file" dialog for imports on the desktop (macOS: NSOpenPanel; Linux: the XDG desktop portal over D-Bus, so no GTK is linked) | `default-features = false`, `xdg-portal` |

New in `Cargo.lock`: `rfd` and, for macOS, `objc2-uniform-type-identifiers`. On Linux it adds nothing else (`libc`, `percent-encoding`, `pollster`, `raw-window-handle` are already in the tree); on macOS it otherwise uses the `objc2` crates winit already brings. Kiosk mode (`--kiosk`) and builds without `file-dialog` use an in-app browser confined to `/media` and `/run/media` instead. Rejected: `rfd`'s default `wayland` feature (not needed for the portal) and `gtk3` (links GTK).

## Addendum 9 (2026-11-29, P3.1.1) [C]
Decided by Claude on the owner's delegation. `axum` is listed in SPEC §14; this addendum records the pins, the features and one deviation from the plan's first choice.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `axum` 0.8 (pinned `=0.8.9`) | `floorlight-hub`, feature `server` (native only) | HTTP routes of the hub (`/health`, `/ws`; pairing and assets follow) | `default-features = false`, `http1`, `tokio` |
| `hyper` 1 (pinned `=1.13.0`, already pulled in by axum) | `floorlight-hub`, feature `server` | `hyper::upgrade::on` for the hand-made WebSocket upgrade | `default-features = false`, `server`, `http1` |
| `hyper-util` 0.1 (pinned `=0.1.21`, already pulled in by axum) | `floorlight-hub`, feature `server` | `TokioIo` turns the upgraded connection into a tokio stream | `default-features = false`, `tokio` |
| `tokio-tungstenite` 0.30 (already pinned) | `floorlight-hub`, feature `server` | the WebSocket protocol on the upgraded connection | `handshake` (for `derive_accept_key`) |

**axum's `ws` feature is off.** `cargo info axum@0.8.9` shows that it depends on `tokio-tungstenite` 0.29, a second tungstenite major next to the workspace's 0.30. As the phase 3 plan (Task 3.1.1, step 1) prescribes for that case, the hub checks the upgrade headers itself, answers `101` with the `Sec-WebSocket-Accept` key from tungstenite, and runs `tokio_tungstenite::WebSocketStream::from_raw_socket` on the hyper upgrade. `cargo tree -d -p floorlight-hub --features server` prints nothing: no duplicate crate.

New in `Cargo.lock`: `axum`, `axum-core`, `hyper`, `hyper-util`, `http-body`, `http-body-util`, `httpdate`, `matchit`, `mime`, `sync_wrapper`, `tower`, `tower-layer`, `tower-service`. All are MIT or MIT/Apache-2.0.

Rejected: axum with `ws` (two tungstenite majors in one binary); hyper alone without axum (the routes for pairing, the web assets and the health check would be hand-written; SPEC §14 names axum).

## Addendum 10 (2026-11-29, P3.1.3) [C]
Decided by Claude on the owner's delegation. `rcgen` was planned in addendum 1.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `rcgen` 0.14 (pinned `=0.14.10`) | `floorlight-hub`, feature `server` | the hub's self-signed ECDSA P-256 certificate, created on first start | `default-features = false`, `crypto`, `pem`, `ring` (no `aws-lc-rs`) |
| `tokio-rustls` 0.26 (pinned `=0.26.6`, already in the tree through tokio-tungstenite) | `floorlight-hub`, feature `server` | the TLS side of the one-port listener (the first byte `0x16` selects TLS) | `default-features = false`, `ring`, `tls12` |
| `rustls` 0.23 (already pinned) | `floorlight-hub`, feature `server` | server config and the client-side `PinnedVerifier` (ADR 0037) | `std`, `ring`, `tls12` |
| `tower-service` 0.3 (pinned `=0.3.3`, already in the tree through axum) | `floorlight-hub`, feature `server` | calling the axum `Router` from the hub's own accept loop | none |

The hub runs its own accept loop instead of `axum::serve`: every connection gets its own task that peeks the first byte, does the TLS handshake if needed (10 s timeout) and then serves HTTP/1.1 with upgrades through `hyper`. A slow client cannot hold up the accept loop. The axum `tokio` feature is therefore off again.

New in `Cargo.lock` and compiled: `rcgen`, `pem`, `yasna`, `time`, `time-core`, `deranged`, `num-conv`, `powerfmt`, `base64`. `Cargo.lock` also lists `x509-parser` and its parsers (`asn1-rs`, `der-parser`, `nom`, `oid-registry`, …) because rcgen declares them as optional; they are not compiled. All are MIT or Apache-2.0.

Rejected: `rcgen` with its default `aws_lc_rs` backend (see addendum 3); generating the certificate with the `openssl` command at runtime (not present on every hub; tests keep using it for user-certificate fixtures, addendum 5).

P3.1.6 (same PR): `zip` (addendum 7, pinned `=9.9.0`) also becomes a direct dependency of `floorlight-app`, with the same single feature `deflate-flate2-zlib-rs`, to read `.floorlight` bundles in `floorlight import`. Nothing new enters `Cargo.lock`. Entry names go through `ZipFile::enclosed_name`, so a `../` entry refuses the whole bundle (zip slip). The hub lock (`hub/lock`) uses `std::fs::File::try_lock` (stable since Rust 1.89), so no `fs2`/`fd-lock` crate is needed.

P3.2.1 (WP3.2 PR): the client role's hub link makes `tokio-tungstenite` (`handshake`), `tokio-rustls`, `rustls` and `futures-util` direct dependencies of `floorlight-app`, with the same pins and features as above. All were already in its tree through `floorlight-ha` and `floorlight-hub`; nothing new enters `Cargo.lock`.

## Addendum 11 (2026-11-29, P3.3.1) [C]
Decided by Claude on the owner's delegation. The browser client runs the shell shared with the native binary (`floorlight_ui::app`). Every crate below was already in `Cargo.lock` through `winit` and `wgpu`; nothing new enters the lock file.

| Crate | Used by | Why | Features |
|---|---|---|---|
| `wasm-bindgen` 0.2 (pinned `=0.2.130`) | `floorlight-web` (wasm32 only) | the `start(canvas_id)` entry called from `index.html` | `std` |
| `wasm-bindgen-futures` 0.4 (pinned `=0.4.80`) | `floorlight-web` (wasm32 only) | runs the async adapter and device request (`spawn_local`) | `std` |
| `web-sys` 0.3 (pinned `=0.3.107`) | `floorlight-web` (wasm32 only) | canvas lookup, `performance.now()` (the injected clock), the query string, the console | `std`, `console`, `Document`, `Element`, `HtmlCanvasElement`, `Location`, `Navigator`, `Performance`, `Window` |
| `js-sys` 0.3 (pinned `=0.3.107`) | `floorlight-web` (wasm32 only) | `Date.now()` for wall-clock time | `std` |
| `wgpu` (already pinned) | `floorlight-render`, wasm32 target only | WebGPU first, WebGL2 as the fallback | `webgpu`, `webgl` |

New internal edges: `floorlight-ui` uses `wgpu` and `egui-wgpu` (the shell owns the surface and the 2D pass) and, behind its new `winit` feature, `winit` (the window-event mapping both hosts share). All three were already pinned and in the tree. `floorlight-ui` stays wasm32-clean; CI checks it with and without `winit`.

Rejected: `console_error_panic_hook` (a three-line `std::panic::set_hook` does the same), `eframe` (a second app framework next to the shared shell), `web-time` (the shell's clock is injected as `now_ms`; winit's `ControlFlow::wait_duration` avoids constructing an `Instant` on the web).

## Addendum 12 (2026-11-29, P3.3.3) [C]
Decided by Claude on the owner's delegation. Build tools for the browser client; nothing new enters `Cargo.lock`.

| Tool or crate | Used by | Why | Version and features |
|---|---|---|---|
| `wasm-bindgen-cli` | `cargo xtask web-build`, CI job `web` | the JS glue for the wasm module | exactly the `wasm-bindgen` crate version (`0.2.130`); xtask refuses another version and prints the install command |
| `wasm-opt` (binaryen) | `cargo xtask web-build` (not with `--dev`), CI job `web` | `-Oz`, strips debug sections | any recent binaryen; only the wasm features rustc emits by default are enabled, so the output runs in Safari 26+ and older Chromium |
| `flate2` 1 (pinned `=1.1.11`, already in the tree through `zip`) | `xtask` | the `.gz` sibling of every web asset (level 9) | `default-features = false`, `zlib-rs` (the backend `zip` already uses) |

A `[profile.web]` (release, `opt-level = "z"`, full LTO, no `strip` so wasm-bindgen still sees the target features) builds the wasm. The plan named a per-package `opt-level` override; a profile also shrinks the dependencies (wgpu, egui), which make up most of the module, and leaves the native release build untouched.

`floorlight-hub` gets the feature `web-assets` (`floorlight-app`: `web`). Its `build.rs` embeds `dist/` with `include_bytes!`. Without `dist/` it warns and embeds nothing, so `cargo clippy --all-features` works without a web build; release builds set `FLOORLIGHT_REQUIRE_WEB=1`, which turns the warning into an error.

Rejected: brotli (a new crate; gzip meets the 5 MiB budget, see the PR), `trunk` (another build tool with its own config; the xtask is about 200 lines), serving `dist/` from disk at runtime (the hub binary would no longer be self-contained).

## Addendum 13 (2026-11-29, P4.2.1) [C]
Decided by Claude on the owner's delegation (phase 4 plan, Q2: option A). The core host fetches media artwork from Home Assistant (SPEC §14 names `ureq`).

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `ureq` 3 (pinned `=3.5.2`) | `floorlight-app` (core host only) | one blocking HTTPS GET per artwork, run in `spawn_blocking` with a 5 s timeout and a 4 MiB body cap | `default-features = false`, `rustls-no-provider` (the `ring` provider the rest of the app uses is passed in, so no second crypto backend), `platform-verifier` |

New in `Cargo.lock`: `ureq`, `ureq-proto`, `utf8-zero`. `rustls`, `rustls-platform-verifier` and `ring` are the versions already in the tree (`cargo tree -d -p floorlight-app` shows no new duplicate from `ureq`).

Trust: `ureq` takes either the platform verifier or a fixed root list, not both. Requests to the HA origin use the custom CA file when one is configured (that is the case where HA has a private certificate) and the platform verifier otherwise; absolute `https://` artwork URLs (streaming CDNs) always use the platform verifier and never carry the HA token.

Rejected: a hand-written HTTP/1.1 client over `tokio-rustls` (chunked bodies, redirects and timeouts are where such code goes wrong), `hyper`'s client (the `client` feature of an already-present crate, but more code around connection handling than one `ureq` call).

## Addendum 14 (2026-11-29, P4.2.1) [C]
Decided by Claude on the owner's delegation (phase 4 plan, Q2: option A).

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `image` 0.25 (already pinned `0.25.10`, until now a dev and `offscreen` dependency) | `floorlight-app` (core host only), now a runtime dependency | decodes PNG and JPEG artwork and scales it into 256 × 256 (Triangle filter) | `default-features = false`, `png`, `jpeg` (`zune-jpeg` was already in the lock file) |

Nothing new enters `Cargo.lock`. `png` brings its own `miniz_oxide` 0.8 next to the 0.9 that `flate2` uses; both were already in the lock file through the render snapshots.

Rejected: decoding on the client (the HA token and URL must stay on the core host, and the web client would need the decoders in its wasm), WebP and GIF (HA's media proxies serve JPEG or PNG).

## Addendum 15 (2026-11-29, P5.2.1) [C]
Decided by Claude on the owner's delegation (phase 5 plan, Q1: option A). The core host computes the live sun position (SPEC §14 and ADR 0019 name `solar-positioning`).

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `solar-positioning` 0.8 (pinned `=0.8.0`, the API changed between minors) | `floorlight-core` (`sun`) | NREL SPA azimuth and elevation (±0.0003° per the paper) with refraction; ΔT estimate; MIT | `default-features = false`, `std` only: no `jiff`; the Julian date is computed from Unix milliseconds by hand, so no time crate enters the tree |

New in `Cargo.lock`: `solar-positioning` only (no transitive dependencies with these features). It builds for `wasm32-unknown-unknown`; only the core host calls it, so the web bundle does not grow.

The plan named `spa::time_dependent` and `spa::solar_position`; that module is private in 0.8.0, so `SolarPositions::new().at_from_julian(..)` is used, which runs the same SPA steps.

Rejected: a hand-written SPA (hundreds of periodic-term coefficients, easy to get subtly wrong), the simpler Grena3 model of the same crate (no elevation input, valid 2010–2110 only).

## Addendum 16 (2026-11-30, P6.2.2) [C]
Decided by Claude on the owner's delegation (phase 6 plan, D8). SPEC §14 names `keyring` 4 for the optional system keyring.

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `keyring-core` 1 (pinned `=1.1.0`) | `floorlight-app`, feature `keyring` | the keyring ecosystem's entry API (`Entry`, `set_default_store`) | `default-features = false` |
| `apple-native-keyring-store` 1 (pinned `=1.0.3`) | `floorlight-app`, feature `keyring`, macOS only | the macOS Keychain store | `default-features = false`, `keychain` |

New in `Cargo.lock`: these two crates only. MIT OR Apache-2.0.

Deviation from SPEC §14: not the `keyring` 4 umbrella crate. Its own docs tell applications to link `keyring-core` and the stores they need, and its `v1` feature pulls the Linux store `zbus-secret-service-keyring-store` 1.0.1, which depends on zbus 5 crates that RustSec marks unmaintained (RUSTSEC-2026-0370, -0371, -0372; merged into zbus 6) — `cargo deny` fails on them. Linux therefore keeps the 0600 `credentials.toml` (the documented fallback) until a Secret Service store on zbus 6 exists; then it is added here with its own addendum.

Rejected: `dbus-secret-service-keyring-store` (vendored libdbus C build, harder cross builds for aarch64), `linux-keyutils-keyring-store` (kernel keyring, not persistent across reboots).

## Addendum 17 (2026-11-30, P6.6.3) [C]
Decided by Claude on the owner's delegation (phase 6 plan). The admin's "issue code" view shows a QR code of the hub's pairing page with the code filled in.

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `qrcodegen` 1 (pinned `=1.8.0`) | `floorlight-ui` (`qr`) | QR encoding (version selection, Reed–Solomon, masking) by Project Nayuki; no dependencies, builds for `wasm32-unknown-unknown`; MIT | `default-features = false` (it has none) |

New in `Cargo.lock`: `qrcodegen` only. The encoder runs once per issued code (cached), never per frame; the modules are painted as egui rectangles (no texture). The URL carries the 6-digit pairing code only, never a token; the hub's `/pair` page fills in exactly six digits and ignores anything else.

Rejected: a hand-written encoder (hundreds of lines of Reed–Solomon and masking with no test oracle), `qrcode` (pulls `image` features for rendering we do not need).

## Addendum 18 (2026-11-30, owner test after phase 6) [C]
Decided by Claude on the owner's delegation. The owner could not paste into any text field of the native app (HA login, token, hub address): `egui-winit` was built without its `clipboard` feature, so Cmd/Ctrl+V and copy did nothing.

| Crate | Used by | Why | Version and features |
|---|---|---|---|
| `egui-winit` feature `clipboard` (crate pinned `=0.37.0`) | `floorlight-app` | the system clipboard for egui text fields: paste and copy | adds `arboard` (macOS, X11) and `smithay-clipboard` (Wayland) |

New in `Cargo.lock`: `smithay-clipboard` 0.7.3 with `smithay-client-toolkit` 0.20.0, `calloop` 0.14.5, `calloop-wayland-source` 0.4.1 and two `wayland-protocols-*` crates (all MIT); `arboard` 3.7.0 was already locked. Versions are pinned by `egui-winit =0.37.0` and `Cargo.lock`. `arboard`'s Windows-only `clipboard-win` and `error-code` are BSL-1.0 (OSI-approved, permissive); floorlight has no Windows build, so `deny.toml` allows BSL-1.0 for exactly these two crates.

The web client is not changed here (whether paste works in the browser is checked separately). The clipboard is read only on a paste shortcut, never per frame.

Rejected: an own clipboard bridge per platform (three native APIs for what egui-winit already wraps).

Same session, same cause class: the owner saw an empty box instead of ▶ on a media card. egui 0.37 ships the symbol fonts (NotoEmoji-Regular, emoji-icon-font, both already in `epaint_default_fonts`, addendum 4) only with its `monochrome_emoji_fonts` feature, which `floorlight-ui` now enables. No new crate. The web client's first load grows from 2.62 to 3.06 MiB gzip (budget 5 MiB), the native binary to 16.4 MiB (budget 40 MiB). Twelve symbols that even these fonts lack (→ ⇧ ⇪ ⌂ ⌫ ⏎ ⏯ ▲ ▼ ● ✎ ✕) were replaced by covered ones; `crates/ui/tests/glyphs.rs` checks every non-ASCII character in the UI's string literals and Fluent files against the fonts.

## Addendum 19 (2026-11-30, phase 8 planning) [U]
Owner decision with the redesign ([ADR 0040](0040-ui-design-system-on-egui.md)). **No new crate.** The redesign vendors two asset sets, which this addendum records like dependencies:

| Asset | Used by | Why | Licence | Version |
|---|---|---|---|---|
| Geist and Geist Mono, static TTFs (Geist Light/Regular/Medium/SemiBold, Geist Mono Regular/Medium) | `floorlight-ui` (`include_bytes!`), the hub's `pair.html` (woff2) | the design's typography | SIL OFL 1.1 (`crates/ui/assets/fonts/OFL.txt`) | the latest tagged release of `vercel/geist-font` at P8.1.3, recorded in `crates/ui/assets/fonts/README.md` |
| Lucide icons, SVG subset | `cargo xtask icons` → `crates/ui/src/ds/icons_gen.rs` | the design's stroke icons, drawn as vector paths | ISC (`crates/ui/assets/icons/LICENSE`) | the latest tagged release of `lucide-icons/lucide` at P8.1.4, recorded in `crates/ui/assets/icons/README.md` |

Removed at the same time: egui's `default_fonts` and `monochrome_emoji_fonts` features in `floorlight-ui` (addendum 18's symbol fonts are no longer needed, because icons are vector paths). The xtask SVG converter is our own code (a small path-data parser); no `usvg`/`resvg`.

Rejected: `egui_phosphor` and other icon-font crates (they couple to egui releases, and a font has a fixed stroke weight), and `resvg` + `tiny-skia` at runtime (new crates, a texture per size and colour).

## Addendum 20 (2026-12-01, P8.8.1) [C]

**No new crate.** Two more `web-sys` features in `floorlight-web` (wasm32 only), at the pinned `=0.3.107`: `CssStyleDeclaration` and `HtmlElement`. The web client reads the phone's safe-area insets (D23) from CSS variables that `index.html` sets on `<body>` from `env(safe-area-inset-*)` (`Window::get_computed_style(&body)` → `get_property_value`) and passes them to `Shell::set_insets`, so the header and the tab bar stay clear of the notch and the home bar. Both features only generate bindings; the bundle size does not change measurably.

## Addendum 21 (2026-12-01, planning after preview 4) [U]
Owner decision: on macOS the title bar merges into the app, and the traffic-light buttons sit in the header row (design §11, P8.12.2).

| Crate | Used by | Why | Features | Version |
|---|---|---|---|---|
| `objc2-app-kit` (macOS target only) | `floorlight-app` | Move the window's standard buttons (`NSWindow::standardWindowButton`) so that they are centred vertically in the 56-px header, and put them back after a resize or a fullscreen exit. winit 0.30 has no API for this. | only `NSWindow`, `NSButton`, `NSView`, `NSResponder` (minimal) | `=0.2.2`, the version winit 0.30.13 already pulls in. Not a new crate in the tree. |
| `objc2` (macOS target only) | `floorlight-app` | `MainThreadMarker` and the retained pointer that `objc2-app-kit` hands out | default | `=0.5.3`, the version winit 0.30.13 already uses |

The window itself uses winit's own `WindowAttributesExtMacOS` (`with_titlebar_transparent`, `with_fullsize_content_view`, `with_title_hidden`). No crate is added for Linux, the web or the kiosk.

Rejected:
- a Swift/ObjC shim through a build script (a second toolchain in the build)
- leaving the buttons at the macOS default position (the owner wants them aligned with the header)

Implementation note (P8.12.2, 2026-12-01): AppKit's view getters and frame setters are `unsafe` in objc2-app-kit 0.2, so `crates/app/src/macos_window.rs` carries the workspace's only `#[allow(unsafe_code)]` (the workspace lint stays `deny`), limited to the button layout and its debug probe, each block with a SAFETY note. Features used: `std`, `NSResponder`, `NSView`, `NSControl`, `NSButton`, `NSWindow`.

**No other new crate** for the additions after preview 4:
- the shape kit, SSAO, the media and quick bars are our own code
- the HA add-on uses the existing `tokio-tungstenite` and `axum`
- the image is built with Docker in CI, not with a Rust crate

## Addendum 22 (2026-12-02, rc.8 feedback) [C]
No new crate. `floorlight-app` enables tokio's `signal` feature (tokio is already in the tree): the headless hub ends with exit code 0 on SIGTERM/SIGINT. In the add-on container the hub is PID 1, which ignores SIGTERM without a handler, so the Supervisor killed it after 10 s on every stop and update (exit 137).

## Addendum 23 (2026-12-05, P10.3.2) [C]
No new crate. One more `web-sys` feature in `floorlight-web` (wasm32 only), at the pinned `=0.3.107`: `Crypto`, for `getRandomValues`. An HA panel browser creates its 128-bit device id (ADR 0054) once from the browser's secure random source and keeps it in `localStorage`. The feature only generates bindings.

Rejected: `getrandom` with its `js` backend (a new crate for one call), and `Math.random()` (not meant for ids that must not collide or be guessed).

## Addendum 24 (2026-12-05, P10.7.1) [C]
`resvg` `=0.45.1`, `default-features = false` (no text, no system fonts, no raster images), in **`xtask` only**: `cargo xtask brand` renders the app icon masters (`assets/brand/*.svg`) into every PNG the packages ship and into `floorlight.icns`. It brings `usvg` and `tiny-skia` (which also encodes the PNGs); no product crate gains a dependency, so binary size and the wasm build are untouched. 0.45.1 is not the newest release (0.50.0) on purpose: it is well aged and uses the `tiny-skia` 0.11 already in the lockfile.

Rejected:
- the `icns` crate the step plan named: the `.icns` container is a 8-byte header plus typed PNG entries, about 30 lines in `xtask/src/brand.rs`, verified with macOS `iconutil`. One crate less, and it still runs in Linux CI.
- `iconutil`/`sips` (macOS only, so CI could not check the files) and hand-exported PNGs (not reproducible).

## Addendum 25 (2026-12-06, Dock icon fix) [C]
`objc2-foundation` `=0.2.2` as a direct macOS-only dependency of `floorlight-app`, features `std` and `NSData`. It is already in the tree at this version (through `objc2-app-kit` and winit), so the lockfile gains no crate. `objc2-app-kit` gains the features `NSApplication` and `NSImage`. A bare binary (`cargo run`, `target/release/floorlight`) has no bundle icon, so macOS showed the generic "exec" icon in the Dock; the app now sets the Dock icon at start from the embedded `floorlight.icns` (the same file as the bundle) when it does not run from a `.app`. The `unsafe` setter call sits in `crates/app/src/macos_window.rs` next to the title-bar code, with a SAFETY note.

Rejected: the `.png` masters (no Apple-grid margin, so the icon would look larger than every other Dock icon), and only documenting "start the `.app`" (owners and contributors run `cargo run`).

## Addendum 26 (2026-12-13, 1.3 binary budget) [C]
`flate2` (workspace pin `=1.1.11`, feature `zlib-rs`) as an optional dependency of `floorlight-hub`, behind its `server` feature (where the embedded web client is served). It is already in the tree at this version (through `zip` in `floorlight-app` and in `xtask`), so the lockfile gains no crate. With the 1.3 web client (`opt-level 3`, ADR 0065) the release binary with the embedded web client measured 41.3 MiB on Linux CI against the 40 MiB budget (SPEC §7). The hub now embeds files over 256 KiB that have a `.gz` sibling (the wasm and the JS glue) only compressed and inflates them per request for a client that refuses gzip (every browser accepts it, so this path is rare). That removes about 10 MiB of duplicate data; the budget stays as it is.

Also in the 1.3 rework, without a new crate: `web-sys` gains the `History` feature (browser back and the address bar, ADR 0061).

Rejected: raising the binary budget (owner rule: never loosen a budget silently), going back to `opt-level "z"` for the web build (about 22 % more main-thread time on phones, ADR 0065), and always sending gzip regardless of `Accept-Encoding`.

## Addendum 27 (2026-12-13, owner decision E10) [C]
`png` `=0.17.16`, `default-features = false` (its only defaults are benchmark and nightly switches), in **`xtask` only**: `cargo xtask brand` writes the iOS app icon (`ios/Floorlight/Assets.xcassets/AppIcon.appiconset/floorlight-1024.png`) as 8-bit RGB without an alpha channel, because the App Store refuses an app icon with alpha. `tiny-skia` (addendum 24) can only encode RGBA. The crate is already in the tree at this version through `tiny-skia`, so the lockfile gains no crate; no product crate gains a dependency, and binary size and the wasm build are untouched. `--check` also refuses the icon when it is not RGB.

Rejected:
- a hand-written PNG writer on `flate2` (IHDR, IDAT, IEND and CRC-32: about 40 lines that duplicate a well-tested crate already in the lockfile)
- `image` (much larger, and the newer `png` 0.18 it brings would be a second direct version for one call)
- flattening by hand in an image editor before each upload (not reproducible, and CI could not check it)
