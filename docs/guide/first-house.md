# Your first house

floorlight starts with an example house. Make it yours in the editor.

## Draw or import

- **Draw**: press **E** (desktop) to open the editor. Draw walls with the wall tool (click corners, double-click to finish), add doors and windows on walls, detect rooms by clicking inside a closed outline, add floors in the floor window.
- **Import from Sweet Home 3D**: **Import …** (top left) and pick a `.sh3` file. Walls, doors, windows, rooms and furniture come over; the report says what was skipped.

## Place devices

1. In the editor, pick an object from the library (lamps, switches, sensors, media players, stations, servers) and place it.
2. With the object selected, choose its Home Assistant entity in the object form (**Choose …**).
3. Save with Ctrl/Cmd+S. Every save keeps a backup ([backups](backups.md)).

Sensor objects inside a room give that room its temperature, humidity and CO₂: the room badge and the heatmap use them. The room form can bind sensors explicitly instead.

## Find things again

☰ **Objects** (top left) lists every placed object and, on its *Devices* tab, every Home Assistant device — unplaced ones first. A click flies the camera to the object and opens its panel.
