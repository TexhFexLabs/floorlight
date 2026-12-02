# floorlight – Implementation plan (master index)

> Spec: [../SPEC.md](../SPEC.md) · Decisions: [../decisions/](../decisions/README.md) · Session prompt (one for everything): [MASTER-PROMPT.md](MASTER-PROMPT.md) · Agent rules: [../../CLAUDE.md](../../CLAUDE.md)
>
> Spec and ADRs approved by the owner on 2026-11-28. **No product code until the owner explicitly says to start.**

## How this plan works

| Level | Where | Written when |
|---|---|---|
| Phase → work package (WP) → to-do | `phase-N-*.md` (goal, crates, acceptance, deps, size, flags) | now, all phases |
| Step-level task plan (tests, signatures, commands) | `details/phase-N-*-steps.md` | **at the start of each phase**, because it depends on the code that exists by then. Phase 1 is written now. |
| Status | the ✓ column below (☐ open · ◐ in progress · ☑ done · ⏸ blocked) | updated in the same PR that finishes a to-do |

**Flags**

| Flag | Meaning |
|---|---|
| **S / M / L** | Size: ≤ ½ day / ~1–2 days / ~3–5 days of agent work |
| 👤 | The owner is needed: look, feel, a real device or account, or an action only the owner can take |
| 👁 | Preview stop (phase 8): deploy, ask the owner in the chat and wait for the answer (master prompt mode P) |
| 🧪 | Needs measurement on real hardware (ZimaBoard now; Pi and touch once they are available) |

**Execution mode (owner decision):** one Claude session implements the to-dos itself, without a reviewer per task, and is tuned for throughput: 👤 checkpoints and questions are handled asynchronously through PRs, and the session does not wait for CI. After **each completed phase**, a fresh agent reviews the whole phase (mode B of the single prompt in MASTER-PROMPT.md). Findings are fixed before the next phase starts.

**Owner feedback 2026-11-29:** WP5.F (bugs found in the owner's test) comes before phase 6; its step-level plan is part of the phase 6 step plan (mode C). UI/design wishes are WP6.6 and P6.1.1.

**Owner decision 2026-11-30 (batched blocks and scope):** one PR per block instead of one per work package (see CLAUDE.md, Git workflow). Block 1 = WP6.5 without P6.5.3; block 2 = phase 7; block 3 = UI redesign; release 1.0.0 after block 3. Phase 7 step plan approved in advance. Deferred "with the iOS app, in a few weeks": WP7.2 RoomPlan, WP7.4 WiFi map, P7.8.3 mobile apps. P7.9.1 waits for a Pi. P7.8.1 waits for wgpu 31 on crates.io. P7.7.2 ships a macOS `.app` only, no Homebrew tap.

**Owner decisions 2026-11-30 (UI redesign, block 3 = phase 8):** the redesign is planned as [phase 8](phase-8-ui-redesign.md) from the Claude Design export in [docs/design/](../design/README.md) (decisions U1–U20 there). One branch `wp/8-redesign`, no PR and no CI until P8.R.2; 👁 previews stop and ask the owner (mode P of the master prompt, deployment in [docs/dev/preview.md](../dev/preview.md)); targeted tests (ADR 0040); everything is required for 1.0.0, ordered by priority.

**Owner decisions 2026-12-01 (additions after preview 4):** 14 wishes from the owner's notes, discussed in the chat and planned as WP8.9–WP8.14 (design [§11](../design/README.md), ADRs 0044–0048, ADR 0031 addendum 21). All of them are part of 1.0.0, including the HA add-on. They start after preview 5 and end with preview 6; then the phase review, the PR and the release. Their step-level plan (D27–D40, design §11.4) was approved by the owner on 2026-12-01 ("start"). Before the release: a release candidate (P8.R.3) and the owner's clean-install test (P8.R.4, a hard wait).

**Owner decisions 2026-12-01 (evening, run to the end without the owner):**
- The public add-on repository `TexhFexLabs/floorlight-ha` may be created now; its GHCR images may be public. Goal: a "Add floorlight to my Home Assistant" button → install → the hub runs in HA, configures itself, and a **floorlight** sidebar entry opens the web client; HA admins are floorlight admins; other devices pair from there.
- Sessions may use the owner's HA (rules and access: `~/.config/floorlight-dev/ha-test-access.md`, owner-local): switch only the couch spot, read the sensors, never control the Sonos Move or play media; they may install and test the add-on on it.
- **From here on nothing waits for the owner:** design and architecture decisions are Claude's (record them as before). Preview 6 (P8.14.3) is a self-check against the design references, with the screenshots going into the final PR instead of a chat stop. The release candidate tags `v1.0.0-rc.N` (P8.R.3) and making the add-on images public are approved. P8.R.4 becomes Claude's own clean install of the add-on on the owner's HA plus pairing the Mac app; the owner's clean-slate wipe of ZimaBoard and Mac is **not** done by a session.
- **The one stop:** when everything is done (all to-dos, review fixes, docs and READMEs release-ready, tests green, an RC installed and working from the add-on button), open the phase 8 PR (P8.R.2) to `main`, let CI run, fix it until green, and **do not merge**. Send the owner a German summary with screenshots. After the owner's go: merge, P6.5.3 release 1.0.0, and the owner switches the main repo to public.

**Owner decisions 2026-12-02 (answers to the questions in PR #56):** the phase 8 PR stays open and unmerged; first the follow-ups WP8.F below go onto `wp/8-redesign` (push after each to-do, CI runs on PR #56), then a new RC `v1.0.0-rc.N` and a re-check on the owner's HA (as P8.R.4), then the owner's go → merge → P6.5.3.
- Q1 `ui-anim` budget: **option A** – a new ADR that supersedes the `ui-anim` line of ADR 0042: 8.3 ms stays the goal on GPUs that hold their clock; on low-power Intel iGPUs (the auto-quality class of ADR 0049) UI-only frames are judged by "no dropped frame at 60 Hz" (p95 ≤ 16.7 ms). `budgets.toml` and `xtask budget` follow the ADR, with a test.
- Q2 protocol version: **bump the wire protocol version from 1 to 2** before 1.0.0 (the owner first wrote "1.0.1"; this is the protocol's own integer, not the app version, which stays 1.0.0 – Claude explained this in the chat). Mismatched app and hub must refuse with a clear message.
- Q3 review minors (`docs/reviews/phase-8.md`): **fix M1, M2, M3, M5, M6 before 1.0.0**; record M7's legacy windows as an exemption (ADR 0040 addendum).
- Q4 arm64 `.deb`: **set `Depends` explicitly** (`libc6 (>= 2.31)`).

**Owner decisions 2026-12-02 (late morning, feedback on rc.7 in the HA panel):** the owner had bound the Alexa entity of the Sonos Arc (`alexa_devices`) instead of the Sonos player; rebound, playback and volume work. Into 1.0.0, before the merge of PR #56, as WP8.G: (1) cover art in the add-on (HTTP 403), (2) the pill follows a seek, (3) the Home Assistant page in add-on mode shows the Supervisor connection instead of URL/token/sign-in hints (also over Nabu Casa), (4) the editor's entity picker shows the integration so the Alexa twin is not mistaken for the player, (5) a collapsed "Sound" section in a media player's detail panel with the `number`/`switch`/`select` config entities of the same HA device (bass, treble, balance, loudness, night sound, speech enhancement, sub, surround …). The owner did not allow sessions to control the Arc: tests run against the mock HA, the owner tests on the device.

**Owner decisions 2026-12-02 (afternoon):** rc.9 tested by the owner on the Arc: everything works. Before the release: docs and README in three blocks with the HA add-on as the direct, recommended way (then hub, then hub with display), with a diagram and how to connect phone/browser and the macOS app; three AI skills in the repo (user help, floor plan from a picture → house file or REST upload with a token, developer); then the owner's go to **merge, release 1.0.0 and publish** (WP8.H).

**Approved step-level plans:** phase 1 (2026-11-28), phase 2 (2026-11-28), phase 3 (2026-11-29, Q1: option A), phase 4 (2026-11-29, Q1: A, Q2: A), phase 5 (2026-11-29, Q1–Q3: A), phase 6 incl. WP5.F (2026-11-29, approved in advance by the owner; decisions D1–D12 taken by Claude on the owner's delegation), phase 7 (2026-11-30, approved in advance by the owner; decisions D1–D17 in `details/phase-7-extras-steps.md`), phase 8 (2026-11-30, owner in the chat; decisions U1–U20 in `docs/design/README.md`, D1–D24 in `details/phase-8-ui-redesign-steps.md`), phase 8 additions WP8.9–WP8.14 + P8.R.3/P8.R.4 (2026-12-01, owner in the chat; U21–U35, D27–D40).

**Owner delegation (2026-11-28):** Claude decides open technical questions (choosing the recommended option and recording it in an ADR addendum or a superseding ADR) and merges PRs itself when CI is green and the stack is clean. The owner still runs the 👤 checkpoints.

**Branching:** one branch per work package (`wp/<n.m>-<slug>`); one commit or a few commits per to-do; push after every to-do. At the end of the work package, open a PR; once CI is green the session merges it itself (owner delegation). P1.1.1 is the only direct commit to `main`.

**Order:** follow the dependencies listed in each to-do. Work packages without a dependency between them may run in parallel on separate branches. Recommended critical path for phase 1:
WP1.1 → WP1.3 → WP1.4 → WP1.5 → WP1.6 → WP1.7, with WP1.2 alongside WP1.4.

## Pending owner checkpoints

Sessions add a row here when a 👤 to-do is implemented. A row is removed once the owner confirms it.

| To-do | PR | What to test / decide | Since |
|---|---|---|---|
| P2.2.9 | [#19](https://github.com/TexhFexLabs/floorlight/pull/19) | Touch editor with PIN (mouse emulation only; not verified on touch hardware) | 2026-11-28 |
| P3.3.4 | WP3.3 PR | Phone over HTTPS (WebGPU, orbit p95 ≤ 33 ms with `?stats=1`), plain HTTP (WebGL2), toggle seen next frame, editor text input, Safari 26+ and Firefox desktop; numbers into `docs/perf/phase-3-web.md` | 2026-11-29 |
| P4.1.4 | WP4.1 PR | Heatmap look on the Mac against the real HA: temperature, humidity, CO₂ on Blueprint dark, legend, neutral rooms without sensors; tint strength 0.55 and ramp OK? Screenshots | 2026-11-29 |
| P4.2.1 | WP4.2 PR | Media cards with the real Apple TV, TV and Sonos (Mac standalone and iPhone via the hub): title, artist, artwork, play/pause and volume on the card, previous/next/source in the panel | 2026-11-29 |
| P4.2.2 | WP4.2 PR | Group two or more real Sonos players from the panel, check the mark on every card, ungroup one; report timing | 2026-11-29 |
| P4.2.3 | WP4.2 PR | Real Apple TV: d-pad, select, menu, home, play/pause from the panel; which entity ids HA uses if the remote is not found | 2026-11-29 |
| P4.3.2 | WP4.3 PR | Capture HydroNode fixtures from your HA (`cargo xtask capture-ha`), read and share the file; then bind your station and compare badge, AQI accent and panel with the HydroNode app | 2026-11-29 |
| P4.4.3 | WP4.4 PR | Add ZimaBoard/server via Editor → Dashboards, check auto-mapped tiles and thresholds, inspect layout at full window and 800×480, swipe/tab between servers, open a 24 h chart, restart to verify backfill, and check on iPhone/iPad via the hub | 2026-11-29 |
| P5.3.1 | WP5.3 PR | Dark/light Blueprint look on the Mac and on the iPhone via the hub: Auto switch at sunset (or set the mode in Hub settings), light theme colours, egui panels in both themes; user theme from `<config>/themes/*.toml` | 2026-11-29 |
| P5.2.2 | WP5.2 PR | Sun and shadow optics on the Mac with your real house and HA location: sun patch strength behind windows (it is faint on the dark floor), night ambient (flat 0.45), look at three times of day; snapshots in the PR | 2026-11-29 |
| P5.1.1 | WP5.1 PR | Lamp glow optics on the Mac against the real HA (lamps on, Blueprint dark): billboard size/strength, floor decal radius, spot cone visibility, LED line glow; snapshots in the PR. `orbit-lit` ZimaBoard number from the bench job | 2026-11-29 |
| P6.1.1 | WP6.1 PR | Settings window (⚙ top right, editor bar buttons): usability on the Mac and the iPhone; role and hub status as a client (`--role client --connect server212:7420`), version line, language switch (live), theme import, startup role + restart; what is missing or confusing? | 2026-11-29 |
| P6.3.1 | WP6.3 PR | On-screen keyboard with the mouse: `cargo run -p floorlight-app -- --kiosk`, ⚙ → a text field (kiosk night, hub address): keys, shift, ?123, ⌫, ⏎, ✕; size at 800×480; later on touch hardware | 2026-11-30 |
| P6.3.2 | WP6.3 PR | Kiosk on the ZimaBoard with a monitor under cage (`docs/guide/kiosk.md`): home after 2 min, dim after 5 min, night off, touch/mouse wakes without switching; cursor hides after 3 s; which dimming the log reports | 2026-11-30 |
| P6.4.1 | WP6.4 PR | Proofread the German: `FLOORLIGHT_LANG=de` (or Settings → Language: Deutsch), every window and the browser pairing page; all texts are in `crates/ui/i18n/de/main.ftl`; comment with corrections | 2026-11-30 |
| P6.6.1 | WP6.6 PR | Design tokens in both themes (Mac + iPhone): settings, detail panel, dashboard page, server mini overlay, editor plan colours in dark and light; the redesign replaces the values in `crates/ui/src/style.rs` | 2026-11-30 |
| P6.6.2 | WP6.6 PR | ☰ Objects → tabs Objects and Devices: search, devices grouped and unplaced first, a click focuses the object; does it help to find and place devices? | 2026-11-30 |
| P6.6.3 | WP6.6 PR | Settings → Devices → issue a code: scan the QR with the iPhone; Safari opens the hub's pairing page with the code filled in; pair and land in the web client | 2026-11-30 |
| P6.5.1 | Block 1 PR | Look at `docs/perf/v1.md`; the phone row needs your P3.3.4 numbers (orbit p95 with `?stats=1`) | 2026-11-30 |
| P7.x | Block 2 PR (#55) | Phase 7 by hand (owner: optional, "if Claude tested it, fine"): covers, fans, locks, triggers, roof, wall view, house switch | 2026-11-30 |
| P7.7.1 | Block 2 PR | Install the `.deb` from the draft release on the ZimaBoard (`sudo useradd -r floorlight`, `sudo apt install ./floorlight_*.deb`, `sudo systemctl enable --now floorlight-hub`); runs only after the release tag (block 3) | 2026-11-30 |
| P6.5.2 | Block 1 PR | Read the guides in `docs/guide/` as a new user would; screenshots follow after the redesign | 2026-11-30 |
| P8.9.1 | Phase 8 PR (P8.R.2) | Wall end caps: send the screenshot of the see-through corner you saw (if not yet), then check that corner in your real house with Walls Auto (Mac: `target/release/floorlight --role client --connect 192.168.1.212:7420`); is the cut closed and are the lines clean? Reference: `crates/render/tests/snapshots/corner_low_high.metal.png` | 2026-12-01 |
| P8.12.2 | Phase 8 PR (P8.R.2) | macOS title bar: start the Mac app (`cargo run --release -p floorlight-app -- --demo`); check the traffic lights sit centred in the header row above the logo, drag the window by the empty header (not by search, bell, HA chip), double-click the empty header (zoom), enter and leave fullscreen with the green button (lights come back in place), resize the window. Screenshot: `/tmp/flshot/p8122-titlebar.png` | 2026-12-01 |
| P8.R.4 | Phase 8 PR (P8.R.2) | HA add-on panel in the browser (Claude could not log in as you): open **floorlight** in the HA sidebar (Mac browser, iPhone HA app, Nabu Casa); the panel loads the house the session imported ("Minimal", couch spot); as admin you see Settings and the editor; with a non-admin HA user you see controller rights. The add-on (rc.9) stays installed for this; uninstall it after (docs/guide/clean-slate.md) if you like | 2026-12-02 |

## Owner checkpoints (when you are needed)

| When | What |
|---|---|
| P1.1.5 / P1.1.6 | Run Docker on the Mac; install the ZimaBoard runner |
| P1.6.5, P1.7.1, P1.7.3 | Camera feel; first tap against your real HA; review phase 1 performance |
| P2.1.2–P2.1.5, P2.2.2, P2.3.x | Screenshots of the look; draw your own house; panel usability |
| P3.2.1, P3.3.4 | Mac as a client of the ZimaBoard hub; web client on your phone (HTTPS and HTTP) |
| P4.1.4, P4.2.x, P4.3.2, P4.4.3 | Heatmap look; real Sonos and Apple TV; HydroNode fixture capture; dashboard layout |
| P5.x | Lamp glow, sun and theme look |
| P6.x | Settings usability, German proofreading, kiosk on a monitor, final performance report, **switching the repo to public** |
| P7.2.1, P7.9.1 | LiDAR scans; Pi hardware |

## To-do index

### [Phase 1 – Foundation and vertical slice](phase-1-foundation.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P1.1.1 | Initial commit | S |  |
| ☑ | P1.1.2 | Workspace skeleton | S |  |
| ☑ | P1.1.3 | GitHub Actions CI | M |  |
| ☑ | P1.1.4 | Community files | S |  |
| ☑ | P1.1.5 | Local Docker test environment | S | 👤 |
| ☑ | P1.1.6 | ZimaBoard self-hosted runner | M | 👤 🧪 |
| ☑ | P1.2.1 | Frame and latency metrics | S |  |
| ☑ | P1.2.2 | Memory measurement | S |  |
| ☑ | P1.2.3 | Bench runner and budget checker | M |  |
| ☑ | P1.3.1 | Entity model and cache | M |  |
| ☑ | P1.3.2 | Protocol messages | S |  |
| ☑ | P1.3.3 | Replica and optimistic commands | M |  |
| ☑ | P1.3.4 | In-process transport and wake hook | S |  |
| ☑ | P1.4.1 | HA protocol types | M |  |
| ☑ | P1.4.2 | Sans-io HA client state machine | M |  |
| ☑ | P1.4.3 | Mock HA server | M |  |
| ☑ | P1.4.4 | Native I/O runtime and HA transport | M |  |
| ☑ | P1.4.5 | Paths and credentials | S |  |
| ☑ | P1.5.1 | House RON schema v1 | M |  |
| ☑ | P1.5.2 | Wall extrusion with joins | L |  |
| ☑ | P1.5.3 | Openings | M |  |
| ☑ | P1.5.4 | Floors, ceilings and edges | M |  |
| ☑ | P1.6.1 | App shell and render on demand | M |  |
| ☑ | P1.6.2 | GPU device setup with Pi limits | M |  |
| ☑ | P1.6.3 | Block, wall and edge pipelines | L |  |
| ☑ | P1.6.4 | Headless snapshot tests | M |  |
| ☑ | P1.6.5 | Camera and gestures | M | 👤 |
| ☑ | P1.6.6 | Picking | S |  |
| ☑ | P1.6.7 | egui integration, HUD and i18n foundation | S |  |
| ☑ | P1.7.1 | Tap a lamp, see it in the next frame | M | 👤 🧪 |
| ☑ | P1.7.2 | Allocation and soak checks | S |  |
| ☑ | P1.7.3 | Phase 1 budget report | S | 👤 🧪 |

### [Phase 2 – Switching and editor](phase-2-switching-editor.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P2.1.1 | DeviceKind trait, registry, switch and generic | M |  |
| ☑ | P2.1.2 | Light kinds | M | 👤 |
| ☑ | P2.1.3 | Door and window swing animation | M | 👤 |
| ☑ | P2.1.4 | Tap, long press and confirmation | S |  |
| ☑ | P2.1.5 | Detail panel | M | 👤 |
| ☑ | P2.1.6 | Disconnect user experience | S |  |
| ☑ | P2.2.1 | Editor mode, plan view and undo | M |  |
| ☑ | P2.2.2 | Wall drawing tool | L | 👤 |
| ☑ | P2.2.3 | Room detection | M |  |
| ☑ | P2.2.4 | Openings tool | M |  |
| ☑ | P2.2.5 | Floors management | S |  |
| ☑ | P2.2.6 | Object library and transforms | M |  |
| ☑ | P2.2.7 | Entity assignment | S |  |
| ☑ | P2.2.8 | Save with basic backups | S |  |
| ☑ | P2.2.9 | Touch editor mode with PIN | S | 👤 🧪 |
| ☑ | P2.3.1 | Wall cutaway | M | 👤 |
| ☑ | P2.3.2 | Floor views and exploded view | M | 👤 |
| ☑ | P2.3.3 | Saved views and room focus | S |  |
| ☑ | P2.4.1 | SH3D importer | M | 👤 |
| ☑ | P2.4.2 | Import user interface | S |  |

### [Phase 3 – Hub and web](phase-3-hub-web.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P3.1.1 | Hub server and protocol endpoint | M |  |
| ☑ | P3.1.2 | Pairing, tokens and roles | M |  |
| ☑ | P3.1.3 | TLS and certificate pinning | M |  |
| ☑ | P3.1.4 | House edits through the hub | S |  |
| ☑ | P3.1.5 | Settings split | S |  |
| ☑ | P3.1.6 | Headless bootstrap and credential guard | S |  |
| ☑ | P3.2.1 | `--connect` client | M | 👤 |
| ☑ | P3.3.1 | WASM application shell | L |  |
| ☑ | P3.3.2 | Web transport and authentication | M |  |
| ☑ | P3.3.3 | Web build, embedding and PWA | M |  |
| ☑ | P3.3.4 | Phone test | S | 👤 🧪 |
| ☑ | P3.3.5 | Remote-access documentation | S |  |

### [Phase 4 – Overlays and dashboards](phase-4-overlays-dashboards.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P4.1.1 | Overlay framework | M |  |
| ☑ | P4.1.2 | Redraw policy under live traffic | M | 🧪 |
| ☑ | P4.1.3 | Room labels and climate badges | S |  |
| ☑ | P4.1.4 | Heatmap | M | 👤 |
| ☑ | P4.2.1 | Media card | M | 👤 |
| ☑ | P4.2.2 | Sonos groups | S | 👤 |
| ☑ | P4.2.3 | Apple TV remote | S | 👤 |
| ☑ | P4.3.1 | Station widget | M |  |
| ☑ | P4.3.2 | HydroNode profile | M | 👤 |
| ☑ | P4.4.1 | DataSource trait, HA source and history buffers | M |  |
| ☑ | P4.4.2 | Backfill from the HA recorder | S |  |
| ☑ | P4.4.3 | Dashboard page | M | 👤 |
| ☑ | P4.4.4 | Server object mini overlay | S |  |

### [Phase 5 – Light and sun](phase-5-light-sun.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P5.1.1 | Glow, decal and cone | M | 👤 |
| ☑ | P5.2.1 | Sun position | S |  |
| ☑ | P5.2.2 | Shadow map | L | 👤 🧪 |
| ☑ | P5.3.1 | Theme files, dark/light, auto switch | M | 👤 |
| ☑ | P5.3.2 | Quality presets | S |  |
| ☑ | P5.F.1 | Debug HUD and climate display overlap (owner feedback) | S |  |
| ☑ | P5.F.2 | Sensor objects show their value (badge, sparkline) | M |  |
| ☑ | P5.F.3 | Heatmap shows nothing | S |  |
| ☑ | P5.F.4 | Slider drags orbit the camera | S |  |
| ☑ | P5.F.5 | Empty side lists | S |  |

### [Phase 6 – V1 completion](phase-6-v1-completion.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P6.1.1 | Settings UI | M | 👤 |
| ☑ | P6.1.2 | `.floorlight` bundle export and import | M |  |
| ☑ | P6.1.3 | Backup rotation and restore | S |  |
| ☑ | P6.2.1 | HA login flow | M |  |
| ☑ | P6.2.2 | Optional keyring | S |  |
| ☑ | P6.3.1 | On-screen keyboard | M | 👤 |
| ☑ | P6.3.2 | Kiosk mode and power behaviour | M | 👤 🧪 |
| ☑ | P6.4.1 | Complete German and English | M | 👤 |
| ☑ | P6.6.1 | Design system and panels | M | 👤 |
| ☑ | P6.6.2 | Object and device lists | M | 👤 |
| ☑ | P6.6.3 | Pairing by QR code | S | 👤 |
| ☑ | P6.5.1 | V1 budget verification | M | 👤 🧪 |
| ☑ | P6.5.2 | Documentation | M |  |
| ⏸ | P6.5.3 | Release 1.0.0 and going public (after the redesign, owner 2026-11-30) | S | 👤 |

### [Phase 7+ – Extras (after V1)](phase-7-extras.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P7.1.1 | cover | M |  |
| ☑ | P7.1.2 | climate + fan | M |  |
| ☑ | P7.1.3 | lock | S |  |
| ☑ | P7.1.4 | scene / script / button | S |  |
| ⏸ | P7.2.1 | Spike: real scans | M | 👤 |
| ⏸ | P7.2.2 | RoomPlan importer | M |  |
| ☑ | P7.3.1 | LD2450 targets | M |  |
| ☑ | P7.3.2 | Aqara FP2 zones | S |  |
| ⏸ | P7.4.1 | Measurement mode | M |  |
| ⏸ | P7.4.2 | Simulation (optional) | M |  |
| ☑ | P7.5.1 | Prometheus source | M | |
| ☑ | P7.5.2 | Glances source | S | |
| ☑ | P7.5.3 | Uptime Kuma source | S | |
| ☑ | P7.6.1 | Roof (flat or gable) | M | |
| ☑ | P7.6.2 | Wall view / elevation editing | M | |
| ☑ | P7.6.3 | Active house picker (from P6.1.1) | S | |
| ☑ | P7.6.4 | Assign from the device list (from P6.6.2) | S | |
| ☑ | P7.7.1 | .deb + tarballs amd64/arm64 + systemd units | M | |
| ☑ | P7.7.2 | macOS .app (no Homebrew tap, owner 2026-11-30) | M | |
| ⏸ | P7.8.1 | Upgrade to wgpu 31, winit 0.31 and the matching egui release, as soon as egui supports them | M | |
| ☑ | P7.8.2 | Multiple HA instances (`SourceId` already exists) | M | |
| ⏸ | P7.8.3 | Native mobile apps (iOS/Android via wgpu and winit), evaluated against the PWA | L | |
| ⏸ | P7.9.1 | Pi hardware validation | M | 👤 🧪 |

### [Phase 8 – UI redesign (block 3)](phase-8-ui-redesign.md)

| ✓ | ID | To-do | Size | Flags |
|---|---|---|---|---|
| ☑ | P8.0.1 | Design references, ADRs and plan | S |  |
| ☑ | P8.0.2 | Demo mode | M |  |
| ☑ | P8.1.1 | Themes v2 | M |  |
| ☑ | P8.1.2 | Tokens v2 | S |  |
| ☑ | P8.1.3 | Fonts | M |  |
| ☑ | P8.1.4 | Icons | M |  |
| ☑ | P8.1.5 | Motion | S |  |
| ☑ | P8.1.6 | Layout and density | S |  |
| ☑ | P8.1.7 | Input components | L |  |
| ☑ | P8.1.8 | Surface and data components | L |  |
| ☑ | P8.1.9 | Component gallery | S |  |
| ☑ | P8.1.10 | Preview 1: foundation | S | 👁 |
| ☑ | P8.2.1 | Scene cache | M | 🧪 |
| ☑ | P8.2.2 | Backdrop blur | M | 🧪 |
| ☑ | P8.2.3 | Scene look v2 | M |  |
| ☑ | P8.2.4 | 3D overlays v2 | M |  |
| ☑ | P8.3.1 | Navigation and pages | L |  |
| ☑ | P8.3.2 | 3D view chrome | M |  |
| ☑ | P8.3.3 | Identity and HA info | S |  |
| ☑ | P8.3.4 | Banners and HUD | S |  |
| ☑ | P8.3.5 | Preview 2: shell and 3D | S | 👁 |
| ☑ | P8.4.1 | Panel frame v2 | M |  |
| ☑ | P8.4.2 | Device panels | M |  |
| ☑ | P8.4.3 | Media panel | M |  |
| ☑ | P8.4.4 | Floating card, station, server | S |  |
| ☑ | P8.5.1 | Alerts | M |  |
| ☑ | P8.5.2 | Notifications UI | S |  |
| ☑ | P8.5.3 | Command palette | M |  |
| ☑ | P8.6.1 | Glances extensions | S |  |
| ☑ | P8.6.2 | Dashboard page v2 | L |  |
| ☑ | P8.6.3 | Settings page v2 | L |  |
| ☑ | P8.6.4 | List page | M |  |
| ☑ | P8.6.5 | Pairing and first run | M |  |
| ☑ | P8.6.6 | Preview 3: panels, alerts, search, pages | S | 👁 |
| ☑ | P8.7.1 | Editor shell | L |  |
| ☑ | P8.7.2 | Editor forms and touch input | M |  |
| ☑ | P8.7.3 | Preview 4: editor | S | 👁 |
| ☑ | P8.8.1 | Phone layout | M |  |
| ☑ | P8.8.2 | Kiosk 800×480 and touch density | S |  |
| ☑ | P8.8.3 | Motion pass | M |  |
| ☑ | P8.8.4 | Theme audit | S |  |
| ☑ | P8.8.5 | Strings, docs, screenshots | S |  |
| ☑ | P8.8.6 | Performance verification | S | 🧪 |
| ☑ | P8.8.7 | Preview 5 | S | 👁 |
| ☑ | P8.9.1 | Wall end caps and clean wall lines | M | 👤 |
| ☑ | P8.9.2 | Earlier cutaway (≈ 140–160°) | S |  |
| ☑ | P8.9.3 | Lifted floors and faded hidden markers in "All" | M |  |
| ☑ | P8.9.4 | Right-side chrome: floor stack, heatmap and walls buttons | M |  |
| ☑ | P8.9.5 | Halftone rooms and mini legend | M |  |
| ☑ | P8.9.6 | Quality Ultra | M | 🧪 |
| ☑ | P8.10.1 | Shape kit and mesh atlas | L |  |
| ☑ | P8.10.2 | Object drafts and gallery tab | M |  |
| ☑ | P8.10.3 | Preview 5b: object drafts | S | 👁 |
| ☑ | P8.10.4 | Full object catalogue (≈ 45) | L |  |
| ☑ | P8.11.1 | Media pill | M |  |
| ☑ | P8.11.2 | Quick access pill | M |  |
| ☑ | P8.12.1 | Editor placement ghost | S |  |
| ☑ | P8.12.2 | macOS unified title bar | M | 👤 |
| ☑ | P8.12.3 | Pairing polish (copy, countdown, shortcut) | S |  |
| ☑ | P8.13.1 | Hub add-on mode (Supervisor) | M |  |
| ☑ | P8.13.2 | Ingress listener and auth | M |  |
| ☑ | P8.13.3 | Web client under ingress | M |  |
| ☑ | P8.13.4 | Add-on image, repo `floorlight-ha` and docs | M | 👤 |
| ☑ | P8.14.1 | Strings and docs of the additions | S |  |
| ☑ | P8.14.2 | Performance of the additions (incl. the `ui-anim` fix from preview 5: ZimaBoard ≤ 8.3 ms) | S | 🧪 |
| ☑ | P8.14.3 | Preview 6: final (self-check since 2026-12-01 evening; screenshots into the PR) | S | 👁 |
| ☑ | P8.R.1 | Phase 8 review | M |  |
| ☐ | P8.R.2 | PR, CI green; merge only after the owner's go (the final stop) | S |  |
| ☑ | P8.R.3 | Release candidate 1.0.0-rc.1 (draft pre-release + add-on images) | S |  |
| ☑ | P8.R.4 | Clean install by Claude on the owner's HA: add-on from the button/repository, new house, Mac pairing (no wait; the owner's go comes at the PR; then P6.5.3) | S | 👤 |
| ☑ | P8.F.1 | `ui-anim` budget per owner Q1: new ADR superseding ADR 0042's line, `budgets.toml` + `xtask budget` (low-power iGPU class: p95 ≤ 16.7 ms), test | S |  |
| ☑ | P8.F.2 | Wire protocol version 1 → 2 (owner Q2); refusal message on mismatch, test | S |  |
| ☑ | P8.F.3 | Review M1: quick-access entries keep their source (`hub.toml` `[quick]` stores `source:id`), round-trip test | S |  |
| ☑ | P8.F.4 | Review M2 + M3: unsaved device and hub settings edits survive Settings→Settings navigation and incoming hub settings; flow tests | S |  |
| ☑ | P8.F.5 | Review M5: dhat zero-alloc test covers `blur_backdrop` and UI-only (scene-cache) frames | S |  |
| ☑ | P8.F.6 | Review M6: a viewer's command surfaces (quick chips, media pill, info-card actions) are inactive without greying the scene or blocking panels; flow test | S |  |
| ☑ | P8.F.7 | Review M7: ADR 0040 addendum listing the legacy windows exempt from the ds-only rule | S |  |
| ☑ | P8.F.8 | arm64 `.deb` `Depends: libc6 (>= 2.31)` (owner Q4) | S |  |
| ☑ | P8.F.9 | New RC `v1.0.0-rc.N`, update `floorlight-ha`, re-check on the owner's HA (as P8.R.4), update PR #56; then wait for the owner's go | S |  |
| ☑ | P8.G.1 | Cover art in the add-on: the HTTP base of `ws://supervisor/core/websocket` keeps `/core` (403 from the Supervisor's own API), test | S |  |
| ☑ | P8.G.2 | The media pill follows a seek: a local anchor until HA reports a newer `media_position_updated_at`, test | S |  |
| ☑ | P8.G.3 | Home Assistant page in add-on mode: "Connected through Home Assistant (add-on)", no URL/token/sign-in sections; `HubSettings.addon`, flow test | S |  |
| ☑ | P8.G.4 | Entity picker shows the integration (`EntityInfo.platform`) and lists a media player's own integration before voice-assistant twins, test | S |  |
| ☑ | P8.G.5 | "Sound" section (collapsed) in a media player's detail panel: the config `number`/`switch`/`select` entities of its HA device (`ClientMsg::GetDeviceControls` → `ServerMsg::DeviceControls`, every role may read), sliders/switches with HA's min/max/step; mock-HA test, flow test | M |  |
| ☑ | P8.G.6 | rc.8, add-on update on the owner's HA, re-check (read-only on the Arc), PR #56 update; then wait for the owner's go | S |  |
| ☑ | P8.G.7 | The headless hub ends with exit 0 on SIGTERM/SIGINT (the add-on was killed after 10 s on every stop/update, exit 137); tokio `signal` feature (ADR 0031 addendum 22), process test | S |  |
| ☑ | P8.G.8 | The add-on repo has a `CHANGELOG.md` (HA's update dialog said "No changelog found") | S |  |
| ☑ | P8.H.1 | `GET/PUT /api/house` on the hub port (bearer device token; PUT admin-only, validates parse + geometry, ≤ 4 MiB, every app reloads), integration test | S |  |
| ☑ | P8.H.2 | README and guides in three blocks (HA add-on recommended → hub → hub with display), setup diagram, "Connect your devices" (browser/phone, macOS app, Linux app) | M |  |
| ☑ | P8.H.3 | AI skills in `skills/`: `floorlight-help`, `floorlight-floorplan` (picture → house file → file or `/api/house`), `floorlight-developer`; `docs/guide/house-api.md` | M |  |
| ☐ | P8.H.4 | Merge PR #56, P6.5.3 release 1.0.0, publish the release, make the repository public (owner's go, 2026-12-02) | S |  |
