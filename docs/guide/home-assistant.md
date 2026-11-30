# Home Assistant

floorlight talks to Home Assistant over its WebSocket API. Only the core host (standalone or hub) holds the credentials; clients and browsers never see them.

## Sign in

**Settings → Home Assistant**:

- **Sign in with username and password** (and the code from your authenticator app if you use MFA). floorlight stores an access and a refresh token and renews the access on its own. If you revoke floorlight's session in your HA profile, the app asks you to sign in again.
- **Or a long-lived access token**: create one in your HA profile (Security → Long-lived access tokens) and paste it under *new token*.

The address is the WebSocket URL, for example `ws://homeassistant.local:8123/api/websocket` (or `wss://…` with TLS). For a self-signed HA certificate start with `--ca-file <ca.pem>`.

Signing in from a browser needs HTTPS (or the hub machine itself): a password never travels over plain HTTP.

## Secrets

`credentials.toml` is readable by you only (0600); floorlight refuses to start if it is not. With the `keyring` feature on macOS, **Settings → This device → Secrets** moves the HA token into the Keychain.

## What floorlight uses

Entity states (`subscribe_entities`), the location for the sun (`get_config`), the device registry for lists and stations, the recorder for 24 h history, and service calls when you tap something. Nothing is written to HA otherwise.
