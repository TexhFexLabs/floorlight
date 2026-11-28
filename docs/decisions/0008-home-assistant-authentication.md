# 0008. Home Assistant authentication
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (support both methods); Claude (method and phasing)

## Context
The owner wants both a long-lived access token and a login (Round 2: "login (OAuth)"). A kiosk Pi has no browser for a redirect flow.

## Options considered
- Long-lived token only: simple, but the user has to create a token in the HA UI.
- **Long-lived token first, then HA's native `/auth/login_flow`** (chosen, [C] after the [U] requirement): username, password and MFA, with no browser.
- A browser-based OAuth redirect: needs a browser, which a kiosk doesn't have.

## Decision
- [U] Both methods are supported.
- [C] Phase 1: long-lived token.
- [C] Phase 6 (still V1): the HA login flow, with no browser:
  1. `/auth/login_flow` with username, password and MFA
  2. authorization code
  3. access and refresh token

  It runs over `ureq` in `spawn_blocking` (see 0006).
- [C] In kiosk first setup, the user signs in with username and password through the built-in on-screen keyboard (see 0029).
- Only the core host holds HA credentials. In hub mode, clients never see the HA token.
- [C] On a headless hub, credentials can be entered from a native client, a browser on localhost, or a browser over HTTPS. A plain-HTTP browser can't submit them (see 0033).

## Rationale
- The token unblocks the vertical slice early.
- The native login flow suits a kiosk with no browser.

## Consequences
- Credentials are stored in `credentials.toml` (0600) or the optional keyring (see 0026).
- Markers: the wish for both methods is [U]; the native `/auth/login_flow` method and its phasing are [C], as in SPEC §9.
