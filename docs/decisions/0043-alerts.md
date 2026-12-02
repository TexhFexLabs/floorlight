# 0043. Notifications (alerts)
- Status: Accepted (owner decision, 2026-11-30, redesign planning)
- Date: 2026-11-30
- Decided by: Owner (own rules in the core, scope of rules); Claude (model, timing, protocol)

## Context
The redesign shows a bell with a count, a "2 notices, 1 warning" line in the 3D title block, and warning callouts on markers. There is no aggregated model today. Levels exist only per dashboard tile and per server overlay.

## Decision
- [U] Alerts come from **floorlight's own rules**, computed in the sans-io core (`floorlight-core/src/alerts.rs`) on the core host (standalone, hub, hub+app). They are not taken from HA notifications.
- [U] Rules (thresholds hub-wide in `hub.toml` `[alerts]`, editable in Settings → Hub, admin only):

  | Rule | Fires when | Severity | Default |
  |---|---|---|---|
  | Open | a bound `binary_sensor` with `device_class` door/window/opening/garage_door is on, or a garage `cover` is open, for longer than N minutes | Notice | 10 min |
  | Threshold | a dashboard tile crosses its `warn` / `crit` value | Warning / Critical | the tile's own |
  | Unavailable | an entity bound in the house is `unavailable` for longer than N minutes | Notice | 2 min |
  | Battery | a bound entity's battery (`sensor` with `device_class: battery`, or the `battery_level` attribute) is below P % | Notice | 15 % |

- [C] Model:
  - `Alert { key, severity, rule, entity: EntityRef, object: Option<ObjectId>, since_ms }`
  - Alerts are re-evaluated on entity changes and on a 30 s timer (for the "for longer than" rules), never per frame.
  - The core host sends the full list as a new appended protocol message `Alerts(Vec<Alert>)` only when the list changed. The replica keeps it, and the UI reads it like everything else (the UI never talks to HA or the hub directly).
- [C] UI:
  - the bell badge (count of Warning + Critical, or all if none) and a popover list
  - the title-block line
  - an alert tint on the matching marker callouts
  - a click flies to the object (or opens the dashboard for a threshold alert)
- [C] "Hide" on a card hides that alert on this device until its key changes (local, not synced).

## Consequences
- No new dependency and no new HA subscription.
- Alerts work the same on every client because the hub computes them once.
- A later ADR may add HA persistent notifications as another rule source (the owner chose not to now).

## Addendum 1 (2026-12-02, phase 8 review I1, I2, M10)
- **Deadband.** A threshold alert that is on stays on until the value falls 2 % (at least 0.1) below its threshold; a low battery clears one percent above the limit. A value hovering at a limit no longer flaps the bell, and "Hide" holds.
- **Per tile.** Two dashboard tiles on the same entity keep their own state; the list is re-sent only when it changes for the clients (a value that moved by less than 1 does not count).
- **Open rule as built.** A `cover` with `device_class` garage, gate or door, or one bound as an opening, counts as open while `open` or `opening`. This is the rule of the table above, widened to gates and doors.
