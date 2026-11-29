# 0037. Certificate pinning at pairing
- Status: Accepted (owner decision Q1 = option A, 2026-11-29)
- Date: 2026-11-29
- Decided by: Owner (option A); Claude (mechanism)
- Supersedes: the sentence "Native clients pin it at pairing, and the pairing code confirms the fingerprint" of [0009](0009-connectivity-tls-and-remote-access.md), the matching line of [0033](0033-hub-protocol-pairing-and-roles.md) and of SPEC §8.2 (native transport)

## Context
ADR 0009 says the pairing code "confirms" the hub certificate's fingerprint. A 6-digit code has only 10⁶ values. If the code is mixed into a proof over the fingerprint, an attacker who sits between client and hub on the LAN *during* pairing can try every code offline in milliseconds, find the one that matches the proof, and pair with the real hub in the client's place. So the code alone does not prove the fingerprint. The phase 3 plan raised this as Q1 with three options: A (proof plus a fingerprint the user compares), B (a PAKE such as SPAKE2, new crates), C (a longer code for native clients).

## Decision
- [U] Option A.
- [C] The hub prints the fingerprint next to every pairing code: `pairing code 123456 (admin, valid 5 min) · certificate AB12 CD34 …` (SHA-256 of the DER certificate, uppercase hex in groups of four).
- [C] A native client fetches the certificate once, shows its fingerprint in the same format during pairing, and asks the user to compare it with the hub's line. This is the trust decision, as on SSH's first connection.
- [C] The client then sends `POST /pair` over a connection pinned to that fingerprint, with `fp_proof = HMAC-SHA256(key = code, msg = fingerprint)`. The hub recomputes the proof with its own fingerprint and refuses a mismatch (`FingerprintMismatch`, counted as a failed attempt). A native (postcard) request without a proof counts as a mismatch; only the browser form goes without one. This stops a passive or careless man in the middle and binds the pairing to the certificate the client saw.
- [C] After pairing, the client stores the fingerprint next to its token and accepts exactly that end-entity certificate (`PinnedVerifier`). User-supplied certificate files (`tls_cert`, `tls_key`) are pinned the same way.
- [C] Browsers do not pin: they use the cookie from the pairing page over whatever transport they reached the hub with (HTTPS through a proxy or Tailscale, or plain HTTP; ADR 0009).

## Rationale
- No new dependency (option B would add a PAKE and its curve crates).
- The user already reads the code from the hub's screen or log; the fingerprint is printed on the same line.
- The proof costs nothing and refuses any relay that forwards the request to the hub over another certificate unchanged, for example a TLS-terminating proxy. It does not stop an active attacker: one who terminates the client's TLS reads the code in the request and can compute the proof over the hub's real fingerprint. Against that attacker only the user's comparison of the fingerprint protects, which is why the comparison is the trust decision.
- Correction (2026-11-29, phase 3 review M10): the first version of this ADR said the proof "refuses an active attacker who did not also show the user a matching fingerprint", and the hub accepted a native request without a proof. Both are fixed; the decision itself (option A) is unchanged.

## Consequences
- The pairing dialog shows the fingerprint and a hint to compare it (P3.2.1).
- Re-generating the hub certificate (or switching to user files) means re-pairing native clients (as in ADR 0009).
- The code alone is not a cryptographic proof of the certificate; the documentation says so (`docs/guide/remote-access.md`, P3.3.5).
