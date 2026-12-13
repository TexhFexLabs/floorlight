# House features (1.3)

floorlight 1.3 shows more of the home and controls it faster from the 3D view. Every feature reads entities
you bind in the house file (or in the editor); nothing is taken from Home Assistant areas. The examples below
are RON snippets of a house file (`schema: 2`); fields you leave out are simply off.

## Room control

Tap a room's floor (or its label) in the 3D view: the **room sheet** lists every bound device of the room,
grouped (lights, blinds, climate, media, switches, sensors), with **All off** / **All on**, one brightness for
all dimmable lights, blinds open and close, and the room's scenes. Each device gets its own optimistic call; one
that Home Assistant refuses goes back on its own.

```ron
Room(id: "living", name: "Living room", boundary: ["a", "b", "c", "d"],
     scenes: [Entity("scene.movie"), Entity("script.good_night")]),
```

A device that must stay on (a fridge or a server on a smart plug) can opt out: **All on**, **All off** and the
room's brightness then leave it alone; it stays in the list and switches on its own. In the editor, turn off
"With “All on” / “All off”" in the object's inspector, or write it in the house file:

```ron
Object(id: "fridge", kind: Preset("fridge"), ..., entity: Some(Entity("switch.fridge_plug")), room_switch: false),
```

## Drag to dim

Press and hold a dimmable lamp or a blind with a position, then drag up or down: a bubble shows the value, the
device gets at most 5 calls a second and the final value on release. A tap still toggles, a hold without a drag
opens the detail panel, and a drag that starts at once turns the view.

## Cameras

A **Camera** object bound to a `camera.*` entity draws its field of view on the floor; an optional motion sensor
tints it while it reports motion. A tap opens a snapshot, fetched by the hub through Home Assistant (clients never
see the token), refreshed every 10 seconds while the panel is open. There is no live stream.

```ron
Object(id: "cam_door", kind: Camera, pos: (1.0, 0.2, 2.3), yaw: 45.0, size: (0.12, 0.12, 0.1),
       entity: Some(Entity("camera.front_door")), fov: Some(Fov(h_deg: 90.0, range_m: 5.0)),
       motion: Some(Entity("binary_sensor.front_door_motion"))),
```

## People in rooms

List the people of the house. A marker with their initials stands in the room their area sensor names (Bermuda,
ESPresense and similar `sensor.*_area`), matched to room ids and names, or through `area_map` for other spellings.
Without an area, `home`, away and zones show from the `person` or `device_tracker` state.

```ron
people: [
    Person(entity: Entity("person.anna"), area: Some(Entity("sensor.anna_phone_area"))),
    Person(entity: Entity("device_tracker.ben_phone")),
],
area_map: [("Lounge", "living")],
```

## Energy

A `power` sensor (W or kW) on an object shows as a badge on it; a smart plug's own entity or its
`current_power_w` attribute counts too. Rooms total their objects, or use their own meter. The energy card reads
the home's flow; grid is positive while importing, battery positive while discharging, and home defaults to
grid + solar + battery.

```ron
Object(id: "tv", kind: Preset("tv"), ..., power: Some(Entity("sensor.tv_power"))),
Room(id: "office", ..., power: Some(Entity("sensor.office_circuit_power"))),
energy: Some(EnergyFlow(grid: Some(Entity("sensor.grid_power")), solar: Some(Entity("sensor.pv_power")),
                        battery: Some(Entity("sensor.battery_power")))),
```

## Appliances

Washer, dryer, dishwasher and oven objects glow while they run (a power sensor above a threshold, default 5 W, or
the status words appliances report) and show the time left when a sensor provides it (minutes, a duration or an
end time). A tap opens the panel; it never switches a plug off mid-cycle.

```ron
Object(id: "washer", kind: Appliance(Washer), pos: (3.0, 1.0, 0.0), yaw: 0.0, size: (0.6, 0.6, 0.85),
       entity: Some(Entity("sensor.washer_status")),
       appliance: Some(ApplianceBinding(power: Some(Entity("sensor.washer_power")), threshold_w: Some(8.0),
                                        remaining: Some(Entity("sensor.washer_remaining"))))),
```

## Robot vacuum

A **Vacuum** object at the dock shows the robot's state; a tap pauses it at once or, after you confirm, starts it;
the panel sends it home. A
room with a `vacuum_segment` (the robot's map room id) offers **Clean this room** in its sheet
(`vacuum.send_command` with `app_segment_clean`, the Roborock and Xiaomi way).

```ron
Object(id: "robot", kind: Vacuum, pos: (5.0, 4.3, 0.0), yaw: 0.0, size: (0.35, 0.35, 0.1),
       entity: Some(Entity("vacuum.robot"))),
Room(id: "kitchen", ..., vacuum_segment: Some("17")),
```

## Heatmap sources

Besides temperature, humidity and CO₂, the heatmap can show room power and any numeric sensor bound to a room
(the room form's values, a sensor object standing in it) or placed as a **measuring point** (an ESPHome
`wifi_signal` sensor, a lux sensor). Measuring points are interpolated over the rooms of their floor; a room with
points of its own uses only those. Known kinds have fixed scales (Wi-Fi signal −90 to −30 dBm, brightness 0 to
500 lx, fine dust, noise, battery); other kinds use the range of their values.

```ron
measurements: [
    Measurement(id: "ap_hall", pos: (4.0, 2.0, 1.0), entity: Some(Entity("sensor.hall_esp_wifi_signal"))),
],
```

## Kiosk screensaver

On a wall display the house can turn slowly after an idle time: [kiosk.md](kiosk.md).

## Editor additions

Floor-plan underlay with two-point calibration, stairs, floor openings and hip and shed roofs:
[first-house.md](first-house.md).
