# Backups and moving to another device

## House backups

Before every save floorlight keeps the previous house: the last 20 saves, one per day for 14 days, and at most 50 MB in all (oldest first; the newest backup of a house always stays). A file that needs an update to a newer format is backed up before it is changed.

**Settings → Backups** lists them by date and kind; **Restore** (after a confirmation) backs up the current house first and sends the restored one to every device.

## A `.floorlight` file

**Settings → Backup file**:

- **Export** writes everything to one file: settings (`config.toml`, `hub.toml`), houses and themes. Tick *include credentials* to take the HA token and the hub pairing along — anyone with that file can control your home, keep it safe.
- **Import** shows what would change (new houses, new or kept themes, changed settings) before you apply it. Houses are added as new files, existing themes are kept, the old settings are kept as `.bak-<time>`. Restart floorlight to use imported settings.

Headless: `floorlight import setup.floorlight [--with-secrets]` (stop a running hub first).

A file from a newer floorlight is refused with a clear message.
