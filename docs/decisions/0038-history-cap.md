# 0038. History cap
- Status: Accepted (owner decision Q1 = option A of the phase 4 plan, 2026-11-29)
- Date: 2026-11-29
- Decided by: Owner (option A); Claude (numbers)
- Supersedes: "with a hard cap (~3 MB / 256 series)" of [0023](0023-server-dashboards-and-history.md) and the matching "hard cap ~3 MB / 256 series" of SPEC §11, and "A hard cap of about 3 MB" of P4.4.1

## Context
The 24 h history keeps 1-minute buckets with min, avg and max as `f32` for up to 256 series: 256 × 1 440 × 3 × 4 bytes = 4 423 680 bytes (4.2 MiB) before any bookkeeping. "~3 MB" does not fit. The phase 4 plan offered three ways out: raise the cap (A), fewer series (B, at most 170), or drop the min band (C).

## Decision
- [U] Option A: 256 series, 1-minute buckets, `f32` min/avg/max.
- [C] The hard cap is **4.5 MiB (4 718 592 bytes)** of heap for the whole history store, asserted by a test (`floorlight-core`, `cap_is_asserted`) with a dhat measurement. A 257th series is refused (`HistoryError::Full`), never evicted silently.
- [U] Nothing is written to disk (unchanged).

## Rationale
- The cap protects the RAM budget of 250 MB; 4.5 MiB is under 2 % of it.
- B and C would cut what the owner asked for (homelab tiles plus room climate already need about 150 series; the min band shows dips the average hides).

## Consequences
- SPEC §11 and ADR 0023 read "~4.5 MB" through this ADR.
- The client mirror of the history holds only the series it shows, so it stays well under the cap.
