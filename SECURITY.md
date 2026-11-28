# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for security problems.

Report them privately through GitHub Security Advisories:
**Security → Advisories → Report a vulnerability** in this repository.

Include what you found, how to reproduce it, and the affected version or commit.
You will get an acknowledgement within 7 days.

## Scope

floorlight handles Home Assistant access tokens and hub device tokens. Of particular interest:

- token or credential leaks (logs, files with wrong permissions, network)
- hub pairing, authentication and role checks
- TLS and certificate pinning between hub and clients
- parsing of house files, bundles and imported files

## Supported versions

floorlight is pre-1.0. Only the latest `main` receives fixes.
