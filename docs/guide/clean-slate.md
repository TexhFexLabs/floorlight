# Starting from a clean slate

Use this before testing a fresh install (for example the Home Assistant add-on, see
[home-assistant-addon.md](home-assistant-addon.md)): it removes every floorlight file,
setting and secret from a machine. **Export a backup first** if you want to keep your
houses (Settings → Backup file → Export, see [backups.md](backups.md)).

floorlight keeps its files in the XDG directories on Linux **and** on macOS
(`crates/app/src/paths.rs`); `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and `XDG_DATA_HOME`
move them if you set them:

| What | Path |
|---|---|
| Settings, houses, HA credentials, hub devices and certificate | `~/.config/floorlight/` |
| Caches (artwork, history, demo files) | `~/.cache/floorlight/` |
| House backups | `~/.local/share/floorlight/backups/` |

## A hub started by hand (Linux, for example a ZimaBoard)

```sh
pkill -f '[f]loorlight --role hub'
rm ~/.local/bin/floorlight
rm -rf ~/.config/floorlight ~/.local/share/floorlight ~/.cache/floorlight ~/floorlight-src
```

The `[f]` keeps `pkill` from matching its own shell. A CI runner on the same machine and
its work directory are not floorlight's and stay.

Check: `pgrep -fa floorlight` prints nothing and `ls ~/.config/floorlight` reports
"No such file or directory".

## A `.deb` install (Linux)

```sh
sudo systemctl disable --now floorlight-hub floorlight-kiosk
sudo apt purge floorlight
sudo userdel --remove floorlight
```

The last line removes the `floorlight` service user and its home `/home/floorlight` with
all its floorlight files; repeat the `rm -rf` from above for your own user if you also
ran the app as yourself.

## macOS

1. Quit floorlight (⌘Q).
2. Remove the app and its files:
   ```sh
   rm -rf /Applications/floorlight.app
   rm -rf ~/.config/floorlight ~/.cache/floorlight ~/.local/share/floorlight
   ```
3. Remove the secrets from the keychain. They are there only if the device used the
   keyring (`[device] keyring = true`); the service is `floorlight`, the accounts are
   `ha_token` and `ha_refresh_token` (`crates/app/src/secret_store.rs`):
   ```sh
   security delete-generic-password -s floorlight -a ha_token
   security delete-generic-password -s floorlight -a ha_refresh_token
   ```
   "The specified item could not be found" means there was none.

Check: `ls ~/.config/floorlight` reports "No such file or directory" and
`security find-generic-password -s floorlight` reports that the item could not be found.

## The Home Assistant add-on

Settings → Add-ons → floorlight → **Uninstall**. Home Assistant deletes the add-on's
`/data` (houses, hub devices, certificate) with it. Paired apps keep their old pairing
(it no longer works with a new hub certificate); remove it on each device with the steps
above.
