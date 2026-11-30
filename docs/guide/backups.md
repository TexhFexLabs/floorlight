# Backups and moving to another device

## Automatic house backups

Before every save, floorlight copies the house file to `~/.local/share/floorlight/backups/`:

- the last **20** saves per house;
- plus **one per day for 14 days**;
- plus one before every schema migration (an update);
- at most **50 MB** in total; the newest backup of every house is always kept.

**Settings → Backups** lists them; **Restore** brings one back (the current house is backed up first, and every connected screen gets the restored house).

## Everything in one file: `.floorlight`

**Settings → Backup file → Export** writes a `.floorlight` file (a zip) with your houses, themes, `config.toml` and `hub.toml`. Tick **Include credentials** to also take the HA token and the hub pairing along; anyone with that file can control your home, so keep it safe.

Import it with **Settings → Backup file → Import** (a preview shows new houses, themes and changed settings before you apply), or on the command line:

```sh
floorlight import setup.floorlight                 # without credentials
floorlight import setup.floorlight --with-secrets  # with credentials
```

Imported houses never overwrite existing ones; existing themes are kept. Both config files are backed up before they change. Credentials are only accepted over a secure connection (the device itself, a native client, or HTTPS).

This is also the fastest way to set up a kiosk: export on your laptop, copy the file to a USB stick, `floorlight import /media/usb/setup.floorlight` on the kiosk.
