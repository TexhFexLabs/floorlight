# Delivering the house

Two ways. Ask the user which one they want; default to the file.

## A. As a file (works everywhere)

Save the result as `<name>.ron` and tell the user how to load it:

- **In the app** (needs the admin role when connected to a hub): **Import …** (3D view:
  layers popover; editor: context bar or **More**), or **Import a house** on the first-run
  screen. It accepts `.sh3` and `.ron` files and reports the walls, doors and windows, rooms
  and objects it read. Save with Ctrl/Cmd+S.
- **On a standalone hub machine** (shell access): `floorlight import house.ron`. The house
  lands in the `houses/` folder under a new name (nothing is overwritten); then pick it in
  **Settings → Hub → Active house**.
- The HA add-on has no shell; use the app import or option B.

`floorlight import` checks the file's syntax and references but not its geometry; the app
reports geometry errors when it loads the house. Option B checks both before it changes
anything.

## B. Upload through the hub's REST API

Full user guide: `docs/guide/house-api.md` in the floorlight repository.

1. **Device token (once).** The user opens **Settings → Devices**, under **New pairing code
   for:** presses **Admin**, and gets a 6-digit code. Then:

   ```sh
   curl -sk -D - -o /dev/null --data-urlencode code=123456 \
     --data-urlencode "name=AI helper" https://<hub>:7420/pair
   ```

   The response header `Set-Cookie: fl_token=<token>; …` carries the device token (the value
   up to the first `;`). No cookie means a wrong or expired code.
   - For the HA add-on, `<hub>` is the Home Assistant host; the add-on option `direct_port`
     (default on) must be on. Form pairing also needs the web client on (default).
   - `-k` because the hub's certificate is self-signed. Better: compare the SHA-256
     fingerprint with the one shown in **Settings → Devices**.
   - The token is a secret. Prefer that the user runs the commands and keeps the token in an
     environment variable (`FL_TOKEN`) rather than pasting it into the chat. It can be
     revoked any time in **Settings → Devices** (**Revoke**).

2. **Back up first:**

   ```sh
   curl -sk -H "Authorization: Bearer $FL_TOKEN" https://<hub>:7420/api/house -o house-backup.ron
   ```

   (`GET` works with any role; 404 means the hub has no house yet.)

3. **Upload:**

   ```sh
   curl -sk -X PUT -H "Authorization: Bearer $FL_TOKEN" -H "Content-Type: text/plain" \
     --data-binary @house.ron https://<hub>:7420/api/house
   ```

| Status | Meaning | What to do |
|---|---|---|
| 200 `{"rev":N}` | Stored; every open app reloads the house at once. | Ask the user to look at it. |
| 400 + text | Parse, validation or geometry error (the text names the id). | Fix it with format.md's error tables, upload again. |
| 401 | Missing, unknown or revoked token. | Pair again. |
| 403 | The token's device is not an admin. | Pair with an **Admin** code. |
| 413 | Larger than 4 MiB. | A hand-built house never is; check for a runaway file. |
| 500 + text | The hub could not store it, has no house file, or the house changed at the same moment. | Retry; if it persists, check the hub log. |

A `PUT` replaces the **whole** active house. Entity bindings the user made in the app
(objects, contacts, room climate) are lost unless your file carries them. If the user
already has a house, `GET` it first and carry over what they want to keep.
