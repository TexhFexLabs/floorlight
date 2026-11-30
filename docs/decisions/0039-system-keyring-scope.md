# 0039. System keyring scope
- Status: Accepted (owner decision, 2026-11-30, phase 6 review M7, option a)
- Date: 2026-11-30
- Decided by: Owner (option a); Claude (mechanism)
- Supersedes: "The optional keyring is Secret Service or the macOS Keychain" of SPEC §10 (`credentials.toml` paragraph) and "`keyring` 4 (feature)" of SPEC §14

## Context
SPEC names `keyring` 4 with Secret Service and the macOS Keychain. The Linux stores of that ecosystem depend on zbus 5 crates that RustSec marks unmaintained (RUSTSEC-2026-0370, -0371, -0372), so `cargo deny` fails. ADR 0031 addendum 16 records the crates actually used.

## Decision
- [U] The optional `keyring` feature stores the HA token and refresh token in the **macOS Keychain** only (`keyring-core` 1.1.0 + `apple-native-keyring-store` 1.0.3, ADR 0031 addendum 16).
- [U] **Linux keeps the 0600 `credentials.toml`**, the documented fallback. The app still refuses looser permissions.
- [C] The hub's device token stays in the file on every platform.
- [C] A Secret Service store comes back with its own ADR 0031 addendum once one exists that builds on maintained zbus 6 crates.

## Consequences
- SPEC §10 and §14 read "macOS Keychain (optional); Linux: 0600 file" through this ADR.
- A bundle export with credentials inlines keyring secrets (phase 6 review I4), so a bundle moves between macOS and Linux.
