# 0004. Hub/client architecture: one binary, several roles
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (approach, V1 timing); Claude (role details)

## Context
In Round 12 the owner raised a new wish:
- one device runs the backend (the "hub") and other devices connect to it
- a Mac runs either standalone or as a client of a remote hub
- a web app is usable from every device in the network
- "performance while swiping > efficiency"

The owner first framed it as a "later add-on, switchable". Round 13 settled the approach and the timing.

## Options considered
- [U] **Approach A: embedded core, with the hub as a role of the single binary** (chosen).
- Hub + web after V1: **Claude's recommendation**. It keeps V1 small.
- [U] **Hub + web in V1** (chosen): the owner chose V1 over Claude's recommendation.

## Decision
- [U] There is one binary, `floorlight`. The role is chosen at setup:

  | Role | What runs |
  |---|---|
  | `standalone` | core + native UI in one process, hub listener off |
  | `hub` | core + hub server, headless |
  | `hub+app` | core + hub server + native UI in one process |
  | `+web` (hub option) | the hub also serves the embedded web client |
  | `client` | native UI connected to a remote hub (`--connect`) |
  | web client | WASM app in a browser, served by the hub (see 0005) |

- [C] `standalone` is `hub+app` with the listener off. Switching the listener on later turns it into `hub+app`.
- [C] `+web` is an option of the hub roles, not a role of its own.
- [U] Only the core host holds HA credentials. Clients pair with the hub (see 0033).
- [U] The phases are renumbered:
  1. foundation
  2. switching + editor
  3. hub + web
  4. overlays + dashboards
  5. light + sun
  6. V1 completion
  7. extras (phase 7+)

  **V1 = phases 1–6.**

## Rationale
- One binary and one data model (see 0006) keep every role on the same code path.
- The owner wants a Pi hub that serves Macs, phones and browsers from V1.

## Consequences
- V1 grows. SPEC lists "V1 size grew (hub + web)" as a risk. The mitigation is strict phase order, the vertical slice first, and budget gates.
- Older log entries that say "Phase 5+" mean the new Phase 7+.
- The binary-size budget includes embedded web assets (see 0024).
