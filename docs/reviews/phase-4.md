# Phase 4 review

- Date: 2026-11-29
- Reviewer: an independent agent (MASTER-PROMPT mode B), with a fresh context and read-only access
- Scope: all of phase 4 as merged on `main` (#33 WP4.1, #34 WP4.2, #35 WP4.3, #36 WP4.4; `git diff 579bbf8..main`, where 579bbf8 is the merge of #32). Checked against SPEC (§4, §8.3, §8.4, §11, §14, §16), the ADRs (0021, 0022, 0023, 0031 addenda 13 and 14, 0035, 0036, 0038), `phase-4-overlays-dashboards.md`, the step plan with its fixed values, its five "Review focus" scenarios and its carry-overs, and the PR descriptions. Also covers the open `idle-live` CPU budget question from #33.
- Fixes: see the "Fix status" table at the end

## Summary

Most of the phase is solid:
- The overlay framework is pure and deterministic, and the layout solver is allocation-free.
- `RedrawPolicy` does what the plan says. Hidden bound changes are applied at the next frame. "When active" flips redraw at once. Numeric values are throttled to 1 s, or 5 s on the dashboard.
- The heatmap stays within its texture limits.
- The artwork URL rule holds:
  - the token goes only to the HA origin;
  - no redirects are followed;
  - other schemes are refused before any request;
  - fetches run off the I/O loop, at most 2 at a time.
- HA events are whitelisted.
- The ADR 0031 addenda are complete: `ureq` is pinned with minimal features, and `cargo deny` passes.
- The wasm crates build and contain no tokio, `std::fs` or OS clock.
- Every test the step plan names exists, apart from two that were folded into other tests.
- fmt, clippy and the 804 tests pass.

**One Critical bug: the history stops working in normal use (C1).** The "clock skew" clamp measures against the newest *sample* in the store, not against the host's clock. After that, `newest_s` can never move forward. The trigger is a startup snapshot where the first bound sensor is older than the others, or any gap of more than 2 minutes, such as an HA restart. From then on, every later sample of every series lands in one old minute. This affects the core host and the client mirror. The tests miss it because they only feed dense samples, and `old_future_and_nan_samples` encodes the flawed rule.

Important:
- **I1:** an artwork image can make the decoder allocate up to 512 MiB, twice in parallel.
- **I2:** `Shell::redraw` and `Shell::wake` allocate and rewrite every scene visibility bit on every frame and every server message. `alloc_orbit` does not cover this path.
- **I3:** analysis of the open `idle-live` budget miss. The cost tracks the message rate, not the frames, and the bench does not run the `Shell` path.
- **I4:** any role can ask for "artwork" of any entity, including camera snapshots.

## Commands run by the reviewer

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets` | 804 passed, 0 failed, 3 ignored |
| `cargo check --target wasm32-unknown-unknown` -p protocol, core, ha, house, render, ui, sources, web | all pass |
| static scan of the wasm crates for `std::fs`, `tokio`, `SystemTime`, `Instant::now`, `Mutex`, `RwLock` | only the feature-gated `ha::tokio_transport` and the pre-existing `house::io` / `render::offscreen` (not phase 4) |
| `cargo deny check` | advisories, bans, licenses, sources ok (warnings: 19 duplicate versions, one `license-not-encountered`, the same as phase 3) |
| `cargo xtask bench --scenario idle --venue mac` | 0 frames, CPU 0.20 % (20 changes/s) |
| `cargo xtask bench --scenario idle-live --venue mac` (twice) | 60 frames / 60 s (1.0 /s), CPU 0.53 % and 0.50 % |
| `sample` (macOS) on the app during `idle-live` | under 0.1 % of samples on-CPU and the binary has no symbols. This cannot locate the cost; it needs `perf` on the ZimaBoard (I3) |
| scratch program (in `/tmp`, depends on `floorlight-core`) | confirms C1: 12 samples 5 min apart end up in 1 bucket. A snapshot with a sensor 5 h old plus 30 min of live CPU samples gives 1 bucket, 300 min in the past |

Not run:
- the 10-minute soak;
- the `toggle`, `toggle --remote` and `orbit` benches;
- the ZimaBoard and Pi benches;
- the web build and size check;
- anything against real HA or Sonos/Apple TV hardware.

## Findings

### Critical

| ID | Finding | Where | Fix and test |
|---|---|---|---|
| C1 | **History stops recording after the first gap of more than 2 minutes, and often right at startup.** `record` clamps a sample to `newest_s` when `t > newest_s + FUTURE_SLACK_S`. `newest_s` is the newest *sample* in the whole store, and it only moves forward to the clamped value. Once two samples are more than 120 s apart, `newest_s` never advances again, and every later sample of every series is put into that minute.<br>**Startup:** the core host feeds the snapshot's `Add` diffs through `HaEntitySource`. If the first bound entity is a quiet sensor (last changed 5 h ago), every later sample, including 30 minutes of live CPU data, collapses into one bucket 5 h in the past (reproduced).<br>**Running:** an HA restart or outage of more than 2 minutes freezes the store until floorlight restarts.<br>**Client mirror:** the same code runs in `Replica::record_history`, and `import` sets `newest_s` from the series' last minute, so a quiet series opened on the page freezes there too.<br>The dashboard tiles, sparklines, charts and backfill-plus-live (P4.4.1–P4.4.3) are therefore wrong in normal use. `old_future_and_nan_samples` asserts the flawed rule, and the other tests feed samples ≤ 60 s apart. | `crates/core/src/history.rs:195-200`, `crates/core/src/replica.rs` (`record_history`), `history.rs:337-340` (`import`) | Clamp against the caller's wall clock, never against a sample: the core host passes `SystemTime`, the client its host clock. A sample is clamped only when `t > now + 120 s`. Tests: `sparse_sensor_keeps_its_minutes` (12 samples 300 s apart → 12 filled buckets), `snapshot_order_does_not_freeze`, `gap_after_reconnect`, `skew_is_clamped_to_now`, and a client-mirror case. |

### Important

| ID | Finding | Where | Fix and test |
|---|---|---|---|
| I1 | **Decompression bomb in artwork decoding.** `fetch` limits the body to 4 MiB, then calls `image::load_from_memory_with_format` with `Limits::default()` (`max_alloc` 512 MiB, no width or height limit). A PNG of about 11 000 × 11 000 pixels compresses to well under 4 MiB and decodes to about 480 MiB; `to_rgba8()` copies it again, and two fetches run in parallel. That is about 1.8 GB peak on the core host against a 250 MB RAM budget. Absolute `https://` pictures come from media metadata the owner does not control. Review focus 3 ("huge … image") is only tested for body size. | `crates/app/src/artwork.rs:289-294` | Check the dimensions from the header before decoding and decode with `Limits { max_image_width/height: 4096, max_alloc: 64 MiB }`. Test: a small body declaring a huge image → empty reply and negative cache entry. |
| I2 | **Every frame and every server message allocates and rewrites every scene visibility bit.** `Shell::redraw` (line 710) and `Shell::wake` (line 1162) always call `sync_dashboard()` → `dashboards_shown(open, selected)`; with the page closed `refresh_scene_visibility()` builds a fresh `Vec` with `floor_states(...)`, clears the `SCENE` bit across the whole policy map and hashes every scene entity again (151 in the bench house). This is floorlight's own per-frame code (ADR 0036) and also runs on every HA delta (50/s in `idle-live`). `alloc_orbit` calls `AppState::frame` directly and never `Shell::redraw`, so it does not catch it. | `crates/ui/src/app/shell.rs:710, 1107-1130, 1154-1163`, `crates/ui/src/app/state.rs:700-709, 763-767` | Only do work when the page state changes, and use `floor_states_into` with a reused buffer. Tests: an allocation check of repeated `dashboards_shown(false, 0)` and a behaviour test of the scene bits. |
| I3 | **`idle-live` CPU budget miss (2.42 % > 2.0 % on the ZimaBoard, owner question open in #33): the likely cause is the per-message cost, not drawing.** On the ZimaBoard `idle` costs 1.02 % at 20 changes/s with 0 frames (#33); scaled to 50 changes/s that is 2.55 %, close to the measured 2.42 %. On the Mac `idle` is 0.20 % and `idle-live` 0.53 % / 0.50 %, i.e. 2.5–2.65 × for 2.5 × the noise, so the 60 frames add almost nothing. Each noise change is one WS frame about 20 ms after the previous one; it is parsed into a `serde_json::Value` tree, applied to the core, sent to the local lane and wakes the UI thread once (the `notified` coalescing never helps at this spacing). The bench also measures less than the real app: it paints no egui and never calls `Shell::wake`/`redraw`. | `crates/app/src/bench.rs` (`IdleLive` loop), `crates/core/src/transport.rs:44-50`, `crates/app/src/io_thread.rs` (HA frame path), I2 | Keep the budget (CLAUDE.md). (1) `perf record -g` on the ZimaBoard during `idle-live` to split the cost between the I/O and UI threads; (2) fix I2; (3) if the UI wake dominates, wake the local UI only for deltas it binds, or batch the HA frames that arrive within one loop turn; (4) make the bench drive `Shell::wake` + `Shell::redraw` headless. Report before and after to the owner in #33. |
| I4 | **Any role can get the "artwork" of any entity, including camera snapshots.** `GetArtwork` is allowed for viewers; `Artwork::request` reads `entity_picture` of whatever entity is named and fetches a relative one with the HA token. `camera.*` entities have `/api/camera_proxy/camera.x?token=…`, `person.*` entities have photos. A viewer device gets 256² snapshots of every camera through the core host. That breaks the plan's "a client names a media player" (D6) and the purpose of the role split. | `crates/app/src/artwork.rs:182-195`, `crates/hub/src/roles.rs:12-15` | Answer only for `media_player.*` entities (an empty reply otherwise, no fetch). Test: `non_media_entities_get_no_artwork`. |

### Minor

| ID | Finding | Fix and test |
|---|---|---|
| M1 | Absolute `https://` pictures go to any host, including loopback, link-local and private LAN addresses. These are credential-less GETs and only a decoded image comes back, but the core host can be used to probe the LAN (success vs failure) (`artwork.rs:168-175`). | Resolve the host first and refuse loopback, link-local, private and ULA addresses unless the host is the HA host. Test: `https://127.0.0.1:<mock>/x.png` → empty reply, no request. |
| M2 | `capture-ha` redaction gaps: an IPv4 address with a port (`192.168.1.20:8123`) or a trailing period is kept; host names without a scheme (`ha.local/api`) are kept; `latitude`/`longitude` attributes are kept — a weather station's location is the home's (`xtask/src/capture.rs`). | Strip a `:port` suffix and trailing punctuation, drop `latitude`, `longitude`, `elevation`, `gps_accuracy`. Extend the redaction test. |
| M3 | History has no "hold last value". HA sends changes only, so a sensor that holds 21.5 °C for 6 h fills one bucket and its chart shows gaps; backfill has the same problem. This follows the plan, but 24 h charts of climate sensors will look mostly empty. | Owner decision: carry the previous value forward into skipped minutes (step hold, bounded by 24 h). Test: one point 6 h ago → 360 filled buckets. |
| M4 | Series bound at runtime are never backfilled (`HistoryHost::bind` on `SetDashboards` or a house save starts them empty; `Backfill::start` runs only on `snapshot_complete`). A server added in the setup panel shows no history until the next reconnect, which undermines the P4.4.3 checkpoint step "add the ZimaBoard … open a 24 h chart". | Start or queue a backfill run for newly bound series. Test: `SetDashboards` with a new tile → the mock sees a `history_during_period` request. |
| M5 | Replies lost while a session is desynced are never sent again: `Session::push` keeps `House`, `SaveResult` and `Dashboards` for the resync, not `History` or `Artwork`, and the UI asks only once (`crates/hub/src/fanout.rs:199-203`). | Keep the last `History`/`Artwork` per session in the lost-reply slots, or make the UI forget open requests on resync. Test in `hub/tests/fanout.rs`. |
| M6 | The client keeps an empty artwork answer forever (`ArtworkCache::insert` stores `None` until LRU eviction), so one timeout means no artwork for that track (`crates/ui/src/overlay/artwork.rs:49-65`). | Store `None` with a 60 s retry time. Test: no request at 30 s, one at 61 s. |
| M7 | `GetHistory` (any role) accepts any number of entities at any rate; each reply can be about 4.4 MB, serialised on the I/O loop. | Deduplicate, cap at `MAX_SERIES`, rate-limit per session. Test: a burst of 100 → at most N replies. |
| M8 | Per-frame allocation in the overlay layout at density `Important` or exploded: `service_up` calls `to_ascii_lowercase()` per service entity. `alloc_orbit` uses marker widgets only (`crates/ui/src/dashboard/tiles.rs:44-52`, `overlay/server.rs:180-186`). | Use `eq_ignore_ascii_case`; extend `alloc_orbit` with the real widget kinds at `Important` density and exploded. |
| M9 | Process deviations: #36 has no PR template checklist, no "To-dos" section and no attribution line; #36 ran the soak for 20 s instead of 10 minutes with the dashboard open, with no reason; P4.1.2 is ☑ while its 🧪 budget is missed and the owner question is not in `docs/plan/README.md`. | Run the 10-minute dashboard soak; add the budget question to the README until it is answered. |

### Nit

| ID | Finding |
|---|---|
| N1 | `ha::wire::parse_iso8601` slices `r[1..3]` and `r[4..6]` of the UTC offset by byte index; a non-ASCII offset panics the I/O thread. |
| N2 | Three ISO 8601 implementations (`ha::wire::parse_iso8601`, `ha::time::iso8601_utc`, `ui::dashboard::tiles::parse_iso8601_unix_s`). Put them in one wasm-clean place. |
| N3 | `AppState::panel_shown` binds `Vis::PANEL` but nothing calls `clear_bound(Vis::PANEL)`: every entity ever opened in a panel stays bound for the session (`state.rs:739-748`). |
| N4 | The Services tile counts a `binary_sensor` as up when `on`; for `device_class: problem`, `on` means a fault (`tiles.rs:44-52`). |
| N5 | `Io::reset_artwork` replaces `Artwork` while fetches still run; `running` restarts at 0, so up to 4 fetches can run at once and old results decrement the new counter. |
| N6 | Undocumented deviations from the plan's file and test map: `sources/src/ha.rs` lives in `lib.rs`; `steady_orbit_overlay_layout_zero_alloc` is part of `steady_orbit_render_path_zero_alloc`; `history_record_is_allocation_free` is part of `cap_is_asserted_and_record_does_not_allocate`. |

## Fix status

Branch `wp/4.R-review-fixes`.

| ID | Status | Commit | Note |
|---|---|---|---|
| C1 | fixed | `6d0eeb7` | `HistoryStore::set_now`; the core host passes its Unix clock, the client `Host::unix_ms` in `Shell::wake` (`Replica::set_wall_clock`). Four store tests, a host test and a mirror test; `old_future_and_nan_samples` now sets the clock |
| I1 | fixed | `29622d7` | `artwork::decode`: header dimensions ≤ 4096 checked first, then decode with `max_alloc` 64 MiB; RGBA input is not copied again. Test `oversize_dimensions_are_refused_before_decoding` |
| I2 | fixed | `6f90a62` | `dashboards_shown` works only on the open → closed transition; `refresh_scene_visibility` uses a reused buffer and stays cleared while the page is open. `alloc_orbit` calls it every frame (red before: 300 allocations); behaviour test `dashboard_page_hides_the_scene_until_closed` |
| I3 | partly | — | The I2 part is fixed. Profiling (`perf` on the ZimaBoard), the wake/batching change and a bench that drives `Shell` stay open with the owner question in #33 (see the README) |
| I4 | fixed | `29622d7` | Only `media_player` entities get artwork. Test `non_media_entities_get_no_artwork` |
| M2 | fixed | `1c3c8de` | Ports, trailing punctuation, scheme-less host paths, and the location keys |
| N1 | fixed | `1c3c8de` | `r.get(..)` instead of slicing |
| M4 | fixed | (this PR) | `HistoryHost::bind` backfills series added after the session's backfill (`Backfill::extend`); test `series_bound_later_are_backfilled` |
| M1, M3, M5–M9, N2–N6 | open | — | Questions for the owner in the session summary and the review-fix PR |
