# House API

The hub has a small HTTP API on its port (7420) to read and replace the current house file.
It is meant for scripts and AI helpers, for example the `floorlight-floorplan` skill in
`skills/`, which builds a house from a floor-plan picture.

| Request | Who | Result |
|---|---|---|
| `GET /api/house` | any paired device | the current house as RON text |
| `PUT /api/house` | admin devices only | replaces the current house; every open app reloads it at once |

Both need a **device token** in the header `Authorization: Bearer <token>`. Browser cookies
are not accepted here.

## 1. Get a device token (once)

1. In floorlight, open **Settings → Devices**. Under **New pairing code for:** press
   **Admin** (for `GET` only, **Viewer** is enough). A 6-digit code appears; it is short-lived,
   so use it right away.
2. Pair from the machine that runs your script:

   ```sh
   curl -sk -D - -o /dev/null \
     --data-urlencode code=123456 \
     --data-urlencode "name=AI helper" \
     https://<hub>:7420/pair
   ```

3. The response header contains `Set-Cookie: fl_token=<token>; …`. The value between
   `fl_token=` and the first `;` is the device token. A wrong or expired code gives no
   cookie, and the redirect goes to `/pair?error=…` instead.

Notes:

- `<hub>` is the hub's address. For the Home Assistant add-on it is the Home Assistant host,
  and the add-on option `direct_port` (default on) must be on so port 7420 is reachable.
- Pairing with a form like this needs the web client on (add-on option `web`, default on;
  on a standalone hub **Settings → Hub → Web client**).
- `-k` skips certificate checking because the hub uses a self-signed certificate. Better:
  compare the certificate's SHA-256 fingerprint with the one shown in **Settings → Devices**
  ("Native clients show this certificate fingerprint while pairing; it must match:"), for
  example with
  `openssl s_client -connect <hub>:7420 </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256`
  (openssl prints the same hex digits as the panel, separated by colons instead of grouped
  in fours).
- The token is a secret: anyone with an admin token can replace your house. Keep it out of
  chats, repositories and shell history where you can. The device shows up in
  **Settings → Devices** under the name you gave; **Revoke** it when you no longer need it.

## 2. Back up the current house

```sh
curl -sk -H "Authorization: Bearer $FL_TOKEN" \
  https://<hub>:7420/api/house -o house-backup.ron
```

Always do this before a `PUT`. The hub also keeps automatic backups (see
[backups.md](backups.md)).

## 3. Replace the house

```sh
curl -sk -X PUT \
  -H "Authorization: Bearer $FL_TOKEN" \
  -H "Content-Type: text/plain" \
  --data-binary @house.ron \
  https://<hub>:7420/api/house
```

Use `--data-binary` (not `-d`), so line breaks survive.

The hub parses the file, checks its references and builds its geometry before it stores
anything. A file that fails any check changes nothing.

## Responses

| Status | Body | Meaning |
|---|---|---|
| 200 | the house (GET) / `{"rev":<number>}` (PUT) | Done. `rev` is the house's new revision. |
| 400 | plain-text error | The file does not parse, a reference or number is invalid, or its geometry is invalid (for example `opening `d1` does not fit into its wall`). Also when the body is not UTF-8. |
| 401 | plain-text error | No `Authorization: Bearer` header, or an unknown or revoked token. |
| 403 | plain-text error | `PUT` from a device that is not an admin. |
| 404 | plain-text error | `GET` on a hub that has no house yet. |
| 413 | | The body is larger than 4 MiB. |
| 500 | plain-text error | The hub could not store the file, has no house file, or the house changed at the same moment (try again). |

The house file format is described in `crates/house/src/model.rs`, `docs/SPEC.md` (§10.1),
`examples/houses/` and, in more detail, `skills/floorlight-floorplan/format.md`.
