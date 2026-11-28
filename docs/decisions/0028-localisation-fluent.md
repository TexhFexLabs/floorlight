# 0028. Localisation with Fluent
- Status: Proposed (pending owner approval)
- Date: 2026-11-28
- Decided by: Owner (languages); Claude (mechanism)

## Context
- [U] Everything in the repo is English.
- [U] The app UI is German and English.

## Options considered
- [C] **Fluent (`fluent-bundle` 0.16) with embedded `.ftl` files** (chosen). No other options are recorded in the sources.

## Decision
- German and English are complete for V1 (phase 6).
- [C] The mechanism is Fluent via `fluent-bundle`, with `.ftl` files embedded in the binary.
- [C] The language follows the system locale and can be overridden. Language is a per-device setting (see 0033).

## Rationale
Fluent handles plurals and grammar cleanly. Embedding the files keeps the single-binary model.

## Consequences
- Every UI string goes through Fluent ids from the start.
