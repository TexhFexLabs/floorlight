# Remote access to the hub (browsers and phones)

The hub serves the web client and the WebSocket on one port, **7420**, with TLS and plain HTTP on the same port. On the home LAN you can open `http://192.0.2.10:7420` directly. For anything else, put HTTPS in front of it. This guide shows two ways.

With the [Home Assistant add-on](home-assistant-addon.md) you need none of this for the panel: it goes through Home Assistant, so HA's own remote access (Nabu Casa, or your own HTTPS for HA) covers it. The [iPhone app](ios.md) signs in to Home Assistant and takes the same way. This guide is for a [standalone hub](hub-and-web.md).

All names and addresses below are placeholders: `hub.example.ts.net`, `floorlight.example.org`, `192.0.2.10`.

## Before you start

1. Build the hub with the web client (once per release):
   ```sh
   cargo install wasm-bindgen-cli --version 0.2.130 --locked   # the exact crate version
   # plus binaryen for wasm-opt: brew install binaryen / apt install binaryen
   cargo xtask web-build
   cargo build --release -p floorlight-app --features web
   ```
2. Run it as the hub: `floorlight --role hub` (headless) or `floorlight --role hub+app` (with its own window).
3. Mint a pairing code on the hub machine: `floorlight hub pair --role controller` (or `viewer`, `admin`). It is valid for 5 minutes and works once.
4. Open the hub in the browser. Without a pairing you land on `/pair`: enter the code and a name for the device. The browser then keeps a cookie (`fl_token`, HttpOnly, SameSite=Strict, 400 days). Revoke a browser in **Settings → Devices**; an open tab of a revoked browser goes back to `/pair`.

The hub setting `web` (on by default) switches the browser client off: with `web = false` the page, its files and the pairing form answer 404. Native clients are not affected.

Add `?stats=1` to the address to see the frame time and the graphics API (WebGPU or WebGL2).

## Why not expose the hub directly

Do not forward port 7420 on your router.

- **No rate limit beyond pairing.** Only the pairing endpoint locks after 5 wrong codes per minute. Everything else trusts the LAN.
- **The threat model is a home LAN.** The hub controls your house. It has had no review against attacks from the internet.
- **The certificate is self-signed.** Browsers warn about it and do not let you install the app or use the service worker. Native floorlight clients pin the certificate's fingerprint instead (ADR 0037); browsers cannot.
- **Plain HTTP leaks the cookie.** Over plain HTTP the cookie is sent without encryption, and browsers fall back to WebGL2 (WebGPU needs a secure context).
- **The cookie is not bound to the port.** Browsers send a cookie to every port of a host name, so `fl_token` also goes to any other service on the hub's name or address, for example Home Assistant on `:8123` on the same machine. Such a service could read it from its logs. Give the hub a name of its own (the Tailscale or Caddy name below) if other services share the machine.

The hub accepts Home Assistant credentials only over a secure transport, and treats a request as local only if it comes from the loopback address without `X-Forwarded-For` (see "How the hub reads proxy headers" below).

## Option A: Tailscale (recommended)

[Tailscale](https://tailscale.com) gives every device of yours a private address and, with `tailscale serve`, a real HTTPS certificate for the hub's `*.ts.net` name. Only your own devices reach it.

On the hub machine (Tailscale installed, logged in, HTTPS certificates enabled in the Tailscale admin console):

```sh
tailscale serve --bg --https=443 http://localhost:7420
tailscale serve status
```

On the phone (Tailscale app connected): open `https://hub.example.ts.net/` and pair.

Notes:
- `tailscale serve` forwards to `localhost:7420`, so the hub sees a loopback peer. It must send `X-Forwarded-Proto: https`, so that the cookie gets the `Secure` flag, and `X-Forwarded-For`, so that the request does not count as local.
- The hub also checks that a browser's `Origin` matches the `Host` it was reached at. This needs the proxy to keep the `Host` header (`hub.example.ts.net`).

**Not verified yet.** Claude has not run these steps. The owner confirms them in the P3.3.4 phone test, and this note is removed once they work.

## Option B: Caddy as a reverse proxy

[Caddy](https://caddyserver.com) gets certificates automatically (Let's Encrypt for a public name, or its internal CA on the LAN). Run it **on the hub machine**, so that the hub sees the proxy as a loopback peer:

```caddyfile
floorlight.example.org {
	reverse_proxy localhost:7420 {
		# Caddy sets these itself; they are listed so it is clear the hub needs them
		header_up X-Forwarded-Proto {scheme}
		header_up X-Forwarded-For {remote_host}
		# keep the Host the browser used: the hub compares it with the Origin
		header_up Host {host}
	}
}
```

Then run `caddy run --config Caddyfile` (or reload the system service) and open `https://floorlight.example.org/`.

For a LAN-only name, use `tls internal` in the site block and install Caddy's root certificate on the phone. Otherwise the browser does not trust the connection, and WebGPU and the service worker stay off.

WebSockets need no extra configuration in Caddy.

**Not verified yet**, as above.

## How the hub reads proxy headers

| The request comes from | `X-Forwarded-Proto: https` | `X-Forwarded-For` | Secure? | Local? |
|---|---|---|---|---|
| TLS on port 7420 | – | – | yes | if the peer is loopback and there is no `X-Forwarded-For` |
| loopback (a proxy on the hub machine) | yes | yes | yes | no |
| loopback, plain | no | no | no | yes |
| any other address | ignored | ignored | only with TLS | no |

Forwarding headers from any peer other than loopback are ignored, because anyone can send them. A proxy on **another** machine therefore always looks insecure and remote to the hub. Worse, the browser's WebSocket is **refused** (`403 foreign origin`): the page was loaded over `https`, so its `Origin` is `https://…`, but the hub sees plain HTTP from the proxy and expects `http://…`. The page loads and then never connects. This is the hub's Origin check working as intended, not a bug. Run the proxy on the hub machine.

## Checked locally

These steps were run on a Mac against a local `hub+app` with `cargo xtask mock-ha`, over plain HTTP on the loopback address:

- the web build (`cargo xtask web-build`, `cargo xtask web-size-check`);
- the release build with `--features web`;
- `floorlight hub pair`;
- pairing in Chrome through `/pair`;
- the WebSocket session.
