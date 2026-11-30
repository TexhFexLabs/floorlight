# Hub and web

One device runs as the **hub** (`--role hub` or `--role hub+app`); other floorlight windows (`--role client`) and browsers connect to it on port 7420.

## Pair a device

1. On the hub (or any admin device): **Settings → Devices**, pick the role (viewer, controller, admin) and issue a code. It is valid for 5 minutes and works once.
2. A **phone or tablet**: scan the QR code next to the code, or open `http://<hub>:7420` and type the code.
3. A **floorlight client**: `floorlight pair --connect hub.local:7420 --code 123456`, then `floorlight --role client --connect hub.local:7420` (or set *Start as: Client of a hub* in the settings). Compare the certificate fingerprint the first time.

Revoke a device under **Settings → Devices**.

## Roles of a session

| Role | May |
|---|---|
| viewer | see everything |
| controller | also switch devices |
| admin | also edit the house, change settings, pair and revoke devices |

## Browsers

Over plain HTTP browsers fall back to WebGL2 and cannot install the app. For full speed and installing, put HTTPS in front of the hub — see [remote access](remote-access.md) (Tailscale or a reverse proxy). Never forward port 7420 to the internet.
