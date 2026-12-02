# Releases, the add-on and forks

## Versions

- One version for the whole workspace: `version` under `[workspace.package]` in the root `Cargo.toml`. SemVer, tags `vX.Y.Z`; release candidates `vX.Y.Z-rc.N` (ADR 0032).
- `CHANGELOG.md` follows Keep a Changelog; every change adds a line under `[Unreleased]`, which becomes the version heading at release.
- The add-on carries its own copy of the version: `version:` in `deploy/addon/repo/floorlight/config.yaml` must equal the workspace version, and `deploy/addon/repo/floorlight/CHANGELOG.md` gets a short user-facing entry (HA shows it in the update dialog).

## Release flow (`.github/workflows/release.yml`)

1. Bump both versions (workspace `Cargo.toml`, add-on `config.yaml`), finalise `CHANGELOG.md`, merge to `main`.
2. Push the tag `v<version>`. Tags are pushed by maintainers only.
3. The workflow (runs only if `github.repository == 'TexhFexLabs/floorlight'`):
   - `draft`: checks that the tag equals `v` + workspace version, creates a **draft** GitHub release (`--prerelease` when the tag contains `-rc.`), notes "See CHANGELOG.md".
   - `linux`: x86_64 and aarch64 via `cross` (old glibc so binaries run on Debian 12/13 and in the add-on image); `cargo xtask web-build` first (needs `wasm-bindgen-cli` pinned to the crate's version and `binaryen`), then `build --release -p floorlight-app --features web` with `FLOORLIGHT_REQUIRE_WEB=1` (the hub must embed the web client), `cargo xtask size-check`, `cargo xtask dist` (tarball), `cargo deb` (`.deb`, `Depends` must not be empty); uploads to the draft.
   - `macos`: aarch64-apple-darwin tarball plus an unsigned `floorlight.app` zip (`cargo xtask macos-app`).
   - `addon`: downloads the Linux tarballs from the draft, copies the binary to `deploy/addon/floorlight-<amd64|arm64>`, builds `deploy/addon/Dockerfile` (Debian trixie-slim, no RUN step on the target arch, so no emulation), checks with `ldd` that the amd64 binary loads, pushes `ghcr.io/texhfexlabs/floorlight-addon-<amd64|aarch64>:<version>`.
4. A maintainer reviews the draft and publishes it by hand.
5. Copy `deploy/addon/repo/` (the source of truth) to the public add-on repository `TexhFexLabs/floorlight-ha` so Home Assistant offers the update. There is no automation for this step.

Local equivalents: `cargo xtask web-build`, `cargo build --release -p floorlight-app --features web`, `cargo xtask dist --target <triple> --bin <path>`, `cargo xtask macos-app --bin <path>`. Packaging assets: `packaging/` (systemd units, macOS `Info.plist`), `.deb` metadata in `crates/app/Cargo.toml` (`[package.metadata.deb]`).

## The Home Assistant add-on

- Image recipe: `deploy/addon/Dockerfile`; entrypoint `/usr/bin/floorlight --role hub`; `SUPERVISOR_TOKEN` switches the binary into add-on mode (files in `/data`, HA via the Supervisor). Ports: 7420 (paired native clients, option `direct_port`), 7421 (ingress panel).
- Add-on repository template: `deploy/addon/repo/` with `repository.yaml`, `README.md`, `floorlight/{config.yaml, DOCS.md, CHANGELOG.md, icon.png, logo.png, translations/{de,en}.yaml}`.
- `config.yaml` key facts: `image: ghcr.io/texhfexlabs/floorlight-addon-{arch}`, `arch: [amd64, aarch64]`, `ingress: true`, `ingress_port: 7421`, `homeassistant_api: true`, options `log_level`, `web`, `direct_port`, `admin_users`.
- Design and trust model: ADR 0048, `docs/guide/home-assistant-addon.md`.

## Forking: what to rename

A fork that publishes its own builds must change every place that names the upstream org, repo or image. As of this writing (`grep -rn "TexhFexLabs\|texhfexlabs"` outside `target/` and `.git/` confirms):

| File | What |
|---|---|
| `deploy/addon/repo/floorlight/config.yaml` | `image:` (your GHCR namespace, lower case), `url:` |
| `.github/workflows/release.yml` | `if: github.repository == 'TexhFexLabs/floorlight'` in job `draft`; `image="ghcr.io/texhfexlabs/floorlight-addon-…"` in job `addon` |
| `deploy/addon/repo/repository.yaml` | `url:` (your add-on repo), `maintainer:` |
| `deploy/addon/repo/README.md` | the my.home-assistant.io badge links (repository URL and the add-on slug `4ddba393_floorlight`; HA derives the slug prefix from the repository URL, so yours differs - look it up after adding your repo to HA) |
| `deploy/addon/repo/floorlight/CHANGELOG.md` | link to the main changelog |
| `deploy/addon/Dockerfile` | `org.opencontainers.image.source` label |
| `Cargo.toml` | `repository` |
| `README.md` | CI badge |
| `packaging/systemd/floorlight-hub.service` | `Documentation=` |
| `crates/app/Cargo.toml` | `.deb` `maintainer` |
| `packaging/macos/Info.plist`, `xtask/src/macos_app.rs` (`BUNDLE_ID`) | bundle id `io.github.texhfexlabs.floorlight` |
| `crates/ha/src/login.rs` | `CLIENT_ID` (the OAuth client id sent to Home Assistant's login flow) |
| `docs/guide/home-assistant-addon.md` and other guides | the add-on repository URL users paste |

Leave alone unless you mean it: `crates/app/src/paths.rs` passes `author: "TexhFexLabs"` to `etcetera`'s app strategy; changing it could move existing users' config/data directories on some platforms.

For GHCR: the workflow pushes with the job's `GITHUB_TOKEN` (`packages: write`); create the packages `floorlight-addon-amd64` and `floorlight-addon-aarch64` under your namespace, make them public so Home Assistant can pull anonymously, and grant your repository's Actions write access to them.

Also keep the licences (`LICENSE-MIT`, `LICENSE-APACHE`; dual MIT OR Apache-2.0) and the Lucide licence in `crates/ui/assets/icons/LICENSE`.
