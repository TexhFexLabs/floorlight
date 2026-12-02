# Contributing to floorlight

Thanks for your interest. The specification is [docs/SPEC.md](docs/SPEC.md), the decisions are in
[docs/decisions/](docs/decisions/README.md), and the architecture is in
[docs/architecture.md](docs/architecture.md). AI agents: load the developer skill
[skills/floorlight-developer/](skills/floorlight-developer/SKILL.md) first.

## Language

Everything in the repository is English: code, comments, commits, docs and ADRs.
The app UI is German and English via Fluent (`crates/ui/i18n/`).

## Before every commit

Run all three and commit only if they pass:

```sh
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
```

The sans-io crates must also build for the web:

```sh
cargo check --target wasm32-unknown-unknown \
  -p floorlight-protocol -p floorlight-core -p floorlight-ha -p floorlight-house \
  -p floorlight-render -p floorlight-ui -p floorlight-sources
```

### Running the Linux CI suite in Docker

On macOS (or any machine with Docker) you can run the Linux CI checks, including the
lavapipe software-Vulkan render tests:

```sh
cargo xtask docker-test
```

## Commits

[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary`.

- Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore`.
- Scope: the crate name without the `floorlight-` prefix: `core`, `ha`, `protocol`, `house`,
  `render`, `ui`, `sources`, `hub`, `app`, `web`, `testkit`, `xtask`. Leave it out for
  repository-wide changes.

## Branches and pull requests

- `main` must always build.
- One branch per work package: `wp/<n.m>-<slug>`. One or a few commits per to-do.
- Open a PR using the template. Link the to-do IDs, update the status in
  `docs/plan/README.md` and add a `CHANGELOG.md` entry under `[Unreleased]`.
- The maintainer merges.

## Architecture decisions (ADRs)

Decisions live in [docs/decisions/](docs/decisions/README.md).

- A change that contradicts the SPEC or an ADR needs the maintainer's agreement first.
- ADRs are never edited to reverse a decision. Instead, write a **new ADR that supersedes**
  the old one and mark the old one as superseded, in the same PR.

## Dependencies

Every new dependency needs an **addendum to ADR 0031** in the same PR that justifies it.
Use minimal features and pin the version in `[workspace.dependencies]`. `cargo deny check`
runs in CI and allows only MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, MPL-2.0 and CC0-1.0.

## Engineering rules (short)

- The core crates are sans-io: no tokio and no `std::fs` outside feature-gated code.
- The UI reads only the client `Replica`; it never talks to Home Assistant or the hub directly.
- No heap allocation per frame in the render path, core and replica.
- Render on demand only: an idle app draws zero frames.
- Test first. Use the mock Home Assistant in `floorlight-testkit` for anything that touches HA.

## Secrets

Never commit tokens, `.env` files or real house files with private data. Example
configurations use placeholders only.
