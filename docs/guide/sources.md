# More Home Assistants and data sources

Besides your Home Assistant, the hub can read entities from more sources: another Home Assistant instance, Prometheus, Glances and Uptime Kuma. They appear like Home Assistant sensors: you can bind them to objects, room badges and server dashboard tiles, and their numbers have a 24 h history.

## Configure

Add one `[[sources]]` entry per source to `~/.config/floorlight/hub.toml` on the hub and restart it. Every source has its own `id` (1 or higher; 0 is your main Home Assistant).

```toml
[[sources]]
id = 2
kind = "home_assistant"
name = "Office"
url = "wss://office.example.com:8123/api/websocket"

[[sources]]
id = 3
kind = "prometheus"
name = "Prometheus"
url = "http://prometheus.local:9090"
period_s = 15            # optional, default 15, minimum 5
queries = [
  { name = "nas_cpu", query = "100 - avg(rate(node_cpu_seconds_total{mode=\"idle\"}[1m])) * 100", unit = "%" },
]

[[sources]]
id = 4
kind = "glances"
url = "http://zimaboard.local:61208"
server = "zima"          # entities sensor.zima_cpu, sensor.zima_mem, sensor.zima_fs_root, …

[[sources]]
id = 5
kind = "uptime_kuma"
url = "http://kuma.local:3001"
slug = "home"            # the status page; entities binary_sensor.kuma_<monitor>
```

The token of another Home Assistant goes into `credentials.toml` on the hub (never into `hub.toml`):

```toml
[sources.2]
token = "a long-lived access token of the office HA"
```

## Use the entities

In house files, an entity of source `n` is written `"n:<entity id>"`, for example `Entity("2:light.office")`. You rarely type this: the editor's entity picker, the device list and the dashboard setup list every source's entities (with the source's `name` as the device) and write the right reference for you. In `hub.toml` dashboards a tile entity is stored as `{ source = 4, id = "sensor.zima_cpu" }`.

- Lights and switches of another Home Assistant can be switched like your own; the command goes to the instance it belongs to.
- Prometheus, Glances and Uptime Kuma are read-only.
- If a data source cannot be reached, its entities show as unavailable until it answers again. If another Home Assistant is down, your main one keeps working; the connection banner always shows the main Home Assistant.
