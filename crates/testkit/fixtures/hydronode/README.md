# HydroNode fixtures

`synthetic.json` follows SPEC §16 (the public HydroNode integration README) and nothing else: one station (`garden`), two sensors, one open `high` incident, one analysis and an air quality index of 42 (`good`).

Fixtures captured from a real Home Assistant (`cargo xtask capture-ha`, redacted) go next to it as `owner-<date>.json`, in the same format: `states` (entity id, state, attributes) and `events` (event type, data). Read a captured file before committing it.
