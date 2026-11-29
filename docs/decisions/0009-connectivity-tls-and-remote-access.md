# 0009. Connectivity, TLS and remote access
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (HA transport, internet via VPN/proxy, hub auth + optional TLS); Claude (native cert pinning, plain-HTTP rules)

## Context
- HA may be reachable over plain `ws://` or over TLS with a private CA.
- The hub serves native clients and browsers.
- Browsers only enable WebGPU and PWA install in a secure context.

## Options considered
- [U] **HA via `ws://` and `wss://` with rustls** (chosen): covers both local and TLS setups.
- [U] **Internet via VPN or reverse proxy only; the hub has its own auth plus optional TLS** (chosen, Round 13) vs exposing the hub directly: direct exposure is a non-goal.
- [C] **Native ↔ hub always encrypted through a pinned self-signed certificate** (chosen) vs depending on the user to supply certificates.

## Decision
- [U] HA transport is `ws://` and `wss://` over rustls. Trust uses the system roots (`rustls-platform-verifier`) plus an optional custom CA file.
- [U] Internet access goes through a VPN or reverse proxy only, and this is documented. The hub never faces the internet directly.
- [U] The hub has its own auth (see 0033). Web TLS is optional, from certificate and key files.
- [C] The hub generates a self-signed certificate. Native clients pin it at pairing, and the pairing code confirms the fingerprint. So native ↔ hub traffic is always encrypted. — *pinning sentence superseded by [0037](0037-certificate-pinning-at-pairing.md): the user compares the fingerprint, and the code binds the pairing to it*
- [C] Over plain HTTP, the web client falls back to WebGL2. HTTPS via a reverse proxy or Tailscale is the documented path to full speed.
- [C] A browser over plain HTTP can't submit HA credentials.

## Rationale
- rustls avoids OpenSSL and supports custom CAs.
- Pinning at pairing gives encryption without a PKI.
- Keeping credentials off plain HTTP protects the HA login.

## Consequences
- Plain-HTTP web setups get WebGL2 only and no PWA install.
- Re-generating the hub certificate means re-pairing native clients.
