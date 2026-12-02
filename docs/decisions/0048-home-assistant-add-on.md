# 0048. Home Assistant add-on with ingress
- Status: Accepted (owner decision, 2026-12-01)
- Date: 2026-12-01
- Decided by: Owner (an add-on in 1.0, HA admins are admins, settings stay in floorlight, a separate add-on repo); Claude (mechanism, trust rules)
- Extends: [0030](0030-distribution.md) (a new distribution channel) and [0033](0033-hub-protocol-pairing-and-roles.md) (a third way to authenticate). Pairing and tokens of 0033 stay for every other client.

## Context
NeonPlan 3D lives in the Home Assistant sidebar. The owner runs **Home Assistant OS** and wants floorlight installable inside HA, with a "floorlight" sidebar entry that opens the web client, and the hub running inside HA.

HACS installs integrations and frontend cards, not add-ons. Add-ons come from an add-on repository (a public Git repo with `repository.yaml`) and run only on HA OS or Supervised.

## Decision
- [U] **An add-on**, not a HACS integration. It lives in a separate public repo `TexhFexLabs/floorlight-ha` with `repository.yaml` and an add-on folder (`config.yaml`, `DOCS.md`, icon, logo, translations).
- [C] **The image:**
  - the release workflow of the main repo builds one image **per HA architecture**, `ghcr.io/texhfexlabs/floorlight-addon-amd64:<version>` and `…-aarch64:<version>`, from the release binaries (plain Debian slim base, no build in HA)
  - the add-on's `config.yaml` lists `arch: [amd64, aarch64]` and `image: ghcr.io/texhfexlabs/floorlight-addon-{arch}`; HA fills in `{arch}` with its own names
  - `homeassistant_api: true`, `ingress: true`, `ingress_port: 7421`, `panel_icon: mdi:floor-plan`, `panel_title: floorlight`, `panel_admin: false` (every HA user sees the entry)
  - `ports: {7420/tcp: 7420}` with the option `direct_port` defaulting to **on**, so native clients (the Mac app) can pair and connect to `<HA host>:7420`; the hub's TLS certificate and pairing store live in `/data` and survive updates
- [C] **HA connection:** in add-on mode (`SUPERVISOR_TOKEN` set) the hub connects to `ws://supervisor/core/websocket` with the Supervisor token. The user enters no HA URL and no token. The normal login flow stays available outside the add-on.
- [U] **Ingress auth:**
  - Requests on the ingress port come only from the Supervisor proxy (`172.30.32.2`); the hub refuses every other peer on that port.
  - The proxy sets `X-Remote-User-Id`, `-Name` and `-Display-Name`. The hub maps the HA user to a role: **HA administrators → `admin`, every other HA user → `controller`**.
  - [C] The admin check reads the user list over the HA WebSocket (`config/auth/list`) and caches it for 5 minutes. If the Supervisor token is not allowed to read it (checked first in P8.13.1), the fallback is an add-on option `admin_users: [ids]`.
  - No pairing in the panel. Clients on port 7420 still pair with a code.
- [C] **Web client under ingress:**
  - every URL is relative to the ingress path (`X-Ingress-Path`), including the WebSocket, the fonts and the artwork proxy
  - the session is the ingress session, so there is no pairing page and no cookie of our own
  - [C] the house is cached in `localStorage` (already used by the web client; no new `web-sys` feature), so a panel that HA re-mounts after navigation shows at once and reconnects in the background
- [U] **Settings:** stay in floorlight's own settings page, which is visible in the panel. The add-on's configuration tab carries only startup options: `log_level`, `web` (on/off), `direct_port` (on/off), `admin_users` (fallback only).
- [C] **Data:** config and houses live in the add-on's `/data` (persisted and included in HA backups).

## Rationale
- Ingress gives the sidebar entry, HA's login and HA's remote access (Nabu Casa) for free.
- The Supervisor token removes the token setup.
- A separate repo keeps the main repo's root clean, and HA only clones the small repo.

## Consequences
- The hub gains an `addon` mode (detected from the environment) with a second listener on 7421 for ingress.
- Tests:
  - `ingress_rejects_other_peers`, `ingress_maps_admin_and_user`, `ingress_paths_are_prefixed`
  - `addon_mode_uses_supervisor_ws`, `admin_list_cached`, `admin_users_fallback`
  - the web client's relative URL builder
- CI: the release workflow gains a multi-arch image job (buildx, GHCR). No new Rust crate.
- 👤 The owner installs the add-on on HA OS from the repo URL, opens the panel on the Mac, the iPhone (HA app) and via Nabu Casa, and checks admin vs non-admin users.
- The add-on repo must be public. The GHCR package is public even while the main repo is still private.

## Addendum 1 (2026-12-01, P8.13.1): the Supervisor token and `config/auth/list`
The check on a real HA OS is still open (it needs the owner's HA or a throwaway VM). Both paths are built, so the check only decides which one carries the roles: the hub asks HA for the user list (`config/auth/list`) every 5 minutes at most; if HA refuses, the `admin_users` option decides and the list is asked for again after 5 minutes. Admins are the HA owner and members of `system-admin`; system-generated users (the Supervisor's own) never get a role from the list.

## Addendum 1 (2026-12-02, phase 8 review I3)
- The image is based on `debian:trixie-slim` (glibc 2.41) instead of `bookworm-slim` (2.36): the amd64 release binary is built on `ubuntu-latest` (glibc 2.39) and might not load on bookworm. It carries the system CA certificates (copied from a stage on the build platform, so no step runs under emulation), because the hub verifies HTTPS (artwork URLs, extra sources) against the system trust store.
- The release job loads each image before pushing it and, for amd64, checks with `ldd` that the binary loads and that the trust store is present.
- That check caught 1.0.0-rc.2: `ubuntu-latest` had moved to glibc 2.43. Both Linux targets are now built with `cross` (an old glibc), so the binaries and `.deb`s run on Debian 12/13 and in the image.

## Addendum 2 (2026-12-02, phase 8 review I4)
- A panel session keeps the role it got when it connected. When a new HA user list changes the set of admins (including the first list after a start, if an admin opened the panel before it arrived), the hub closes every open panel session; the web client reconnects and gets its current role. A demoted admin therefore loses admin rights within one list refresh (at most 5 minutes), as the cache rule above implies.
