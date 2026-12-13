# Connection banner
conn-connecting = Connecting to Home Assistant …
conn-reconnecting = Connection lost. Reconnecting (attempt { $attempt }) …
conn-auth-failed = Home Assistant rejected the access. Sign in again in Settings → Home Assistant.
conn-disconnected = Disconnected from Home Assistant.
conn-cert-changed = The hub's certificate changed. Pair this device again (floorlight pair).
conn-note-paused = Controls paused
conn-retry-in = in { $s } s
conn-open-settings = Open settings
conn-repair = Pair again

# Debug HUD (F3)
hud-fps = FPS
hud-p95 = Frame p95
hud-ram = RAM
hud-gpu = GPU memory
hud-backend = Graphics

# detail panel
panel-state = State
panel-close = Close
panel-kind-light = Light
panel-kind-switch = Switch
panel-kind-onoff = Device
panel-kind-contact = Contact
panel-kind-cover = Cover
panel-kind-climate = Climate
panel-kind-fan = Fan
panel-kind-lock = Lock
panel-kind-media = Media
panel-kind-trigger = Trigger
panel-kind-generic = Sensor
panel-position = { $kind } { $pos } of { $total }
panel-in-room = In the room · { $room }
panel-changed-now = Changed just now
panel-changed-min = { $n ->
    [one] Changed 1 min ago
   *[other] Changed { $n } min ago
}
panel-changed-h = { $n ->
    [one] Changed 1 h ago
   *[other] Changed { $n } h ago
}
panel-changed-d = { $n ->
    [one] Changed 1 day ago
   *[other] Changed { $n } days ago
}
panel-next = Next
panel-prev = Previous
panel-cap-dimmable = dimmable
panel-cap-color-temp = colour temperature
panel-cap-color = colour
panel-state-on = On
panel-state-off = Off
panel-state-open = Open
panel-state-closed = Closed
panel-state-unavailable = Unavailable
panel-state-playing = Playing
panel-state-paused = Paused
panel-state-idle = Idle
panel-state-standby = Standby
panel-state-clear-night = Clear night
panel-state-cloudy = Cloudy
panel-state-exceptional = Exceptional
panel-state-fog = Fog
panel-state-hail = Hail
panel-state-lightning = Lightning
panel-state-lightning-rainy = Thunderstorm
panel-state-partlycloudy = Partly cloudy
panel-state-pouring = Pouring
panel-state-rainy = Rainy
panel-state-snowy = Snowy
panel-state-snowy-rainy = Sleet
panel-state-sunny = Sunny
panel-state-windy = Windy
panel-state-windy-variant = Windy
panel-hint-tap = Tapping the object in the model toggles it too
panel-kelvin-warm = warm { $k } K
panel-kelvin-cold = cold { $k } K
panel-color-custom = Custom colour
panel-gone = This entity is no longer available.
panel-last-changed = Last changed { $time }
panel-turn-on = Turn on
panel-turn-off = Turn off
panel-group = Group
panel-remote = Remote
panel-volume = Volume
panel-sound = Sound
panel-source = Source
media-pill-group = Group
media-pill-source = Source
panel-media-previous = Previous
panel-media-next = Next
panel-media-play-pause = Play / pause
panel-remote-up = Up
panel-remote-down = Down
panel-remote-left = Left
panel-remote-right = Right
panel-remote-menu = Menu
panel-remote-home = Home
panel-brightness = Brightness
panel-color-temp = Colour temperature
panel-color = Colour
ha-disconnected-tooltip = Not connected to Home Assistant. Controls work again once the connection is back.

# editor
editor-title = Editor
editor-view-plan = Plan
editor-view-3d = 3D preview
editor-keys = E close · Tab plan/3D · Ctrl+Z undo · Ctrl+Shift+Z redo
editor-view-3d-short = 3D
editor-view-wall = Wall
editor-wall-view-needs-wall = Select a wall first to open its wall view.
editor-undo = Undo (Ctrl+Z)
editor-redo = Redo (Ctrl+Shift+Z)
editor-save = Save
editor-unsaved-pill = Unsaved
editor-inspector = Inspector
editor-inspector-hint = Select a wall, a door, a window or an object to edit it. Double-click inside walls to make a room.
editor-inspector-hint-touch = Select an object to move, turn or assign it.
editor-count-walls = Walls
editor-count-rooms = Rooms
editor-count-outdoor = Outdoor areas
editor-count-objects = Objects
editor-wall = Wall
editor-node = Corner
editor-length = Length
editor-tool-select = Select
editor-tool-wall = Wall (W)
editor-thickness = Thickness
editor-overlay = Card
editor-overlay-always = Always
editor-overlay-when-active = When active
editor-overlay-never = Never
editor-room-switch = With “All on” / “All off”
editor-room-switch-hint = Off for devices that must stay on, such as a fridge or a server.
station-panel-title = Station
station-incidents = { $n ->
    [one] { $n } open incident
   *[other] { $n } open incidents
}
overlay-media-playing = Playing
overlay-media-paused = Paused
overlay-media-idle = Idle
overlay-media-off = Off
overlay-server-offline = Offline
card-status-ok = OK
card-status-warn = Warning
card-status-crit = Critical
card-status-offline = Offline
card-delta-hour = { $delta } in 1 h
card-source-data = Data source
card-kind-door = Door
card-kind-window = Window
card-open-for = Open for
card-open-dashboard = Open dashboard
card-details = Details
card-hide = Hide
search-group-rooms = Rooms
search-group-objects = Objects
search-group-entities = Entities
search-group-pages = Pages
search-group-actions = Actions
search-empty = Nothing found
search-kind-room = Room
search-kind-page = Page
search-kind-action = Action
search-home-view = Home view
alerts-title = Notifications
alerts-empty = No notifications
alerts-hide = Hide on this device
alert-open = { $n ->
    [one] { $name } open for 1 min
   *[other] { $name } open for { $n } min
}
alert-unavailable = { $n ->
    [one] { $name } unavailable for 1 min
   *[other] { $name } unavailable for { $n } min
}
alert-battery = { $name }: battery { $v } %
alert-threshold = { $server }: { $name } { $value }
alert-service-down = { $server }: { $name } down
announce-open = { $n ->
    [one] Attention: { $name } open for 1 minute
   *[other] Attention: { $name } open for { $n } minutes
}
announce-unavailable = { $n ->
    [one] Attention: { $name } unavailable for 1 minute
   *[other] Attention: { $name } unavailable for { $n } minutes
}
announce-battery = Attention: { $name } battery at { $value } percent
announce-threshold = Attention: { $name } is at { $value }
announce-test = This is a floorlight test announcement
alert-sev-notice = Notice
alert-sev-warning = Warning
alert-sev-critical = Critical
chrome-alerts = { $all ->
    [one] 1 notice
   *[other] { $all } notices
}{ $warn ->
    [0] {""}
    [one] , 1 warning
   *[other] , { $warn } warnings
}
overlay-open-for = { $n ->
    [one] Open for 1 min
   *[other] Open for { $n } min
}
station-title = Bind station
station-bind = Bind station …
station-device = Device
station-manual = No device list (the token is not an admin): choose the values
station-up = Move up
station-order = Shown, in this order
station-search = Search stations and devices
station-group-hydronode = HydroNode
station-group-weather = Weather stations
station-group-other = Other devices
station-values = Values
station-weather-temperature = Temperature
station-weather-humidity = Humidity
station-weather-pressure = Pressure
station-weather-wind_speed = Wind
station-entities = { $n ->
    [one] { $n } entity
   *[other] { $n } entities
}
editor-remote = Remote
editor-room-form-title = Room
editor-room-name = Name
editor-outdoor = Outdoors
editor-climate-temperature = Temperature
editor-climate-humidity = Humidity
editor-climate-co2 = CO₂
editor-clear = Remove
editor-climate-value = Value
editor-climate-add-value = + Value
editor-room-title = New room
editor-area-title = New outdoor area
editor-room-default = Room { $number }
editor-area-default = Outdoor area { $number }
edit-refused-area-crosses = The outdoor area crosses itself. Click its corners in order around it.
edit-refused-area-too-small = An outdoor area needs at least 3 different corners and an area.
edit-refused-void-crosses = The opening crosses itself. Click its corners in order around it.
edit-refused-void-too-small = An opening needs at least 3 different corners and an area.
edit-refused-void-outside-room = An opening must lie inside one room.
edit-refused-walls-cross = Walls would cross each other.
edit-refused-split-hits-opening = A wall cannot be split inside a door or a window.
edit-refused-last-floor = The last floor cannot be deleted.
edit-refused-not-a-number = That is not a number.
edit-refused-look-mismatch = This look does not fit the object.
editor-ok = OK
editor-cancel = Cancel
room-not-closed = This region is not closed: the red circles mark open wall ends.
room-outside = There is no closed region here.
editor-tool-door = Door
editor-tool-window = Window
editor-tool-area = Outdoor area
editor-tool-void = Floor opening (stairwell)
editor-opening-title = Opening
editor-offset = Offset
editor-width = Width
editor-height = Height
editor-sill = Sill
editor-hinge = Hinge
editor-left = left
editor-right = right
editor-swing = Opens
editor-window-kind = Type
editor-window-single = Window
editor-window-double = Double
editor-inward = inward
editor-outward = outward
editor-contact = Contact sensor
editor-contact-left = Contact (left / both)
editor-contact-right = Right contact (optional)
editor-double-contact-hint = One sensor opens both sashes together; two sensors open left and right separately.
editor-delete = Delete
opening-needs-wall = Click on a wall to place the opening.
floors-all = All
floors-up = Move up
floors-down = Move down
floors-title = Floors
floors-name = Name
floors-elevation = Elevation
floors-height = Height
floors-add = Add floor
floors-roof-title = Roof over “{ $name }”
floors-roof-none = None
floors-roof-flat = Flat
floors-roof-gable = Gable
floors-roof-hip = Hip
floors-roof-shed = Shed
floors-roof-slope-dir = Slope towards
floors-roof-pitch = Pitch
floors-roof-ridge = Ridge direction
floors-roof-overhang = Overhang
floors-roof-thickness = Thickness
floors-default-name = Floor { $number }
floors-delete-title = Delete floor
editor-floor-delete-confirm = { $objects ->
    [0] Delete “{ $name }”? Undo brings it back.
    [one] Delete “{ $name }” with its object? Undo brings it back.
   *[other] Delete “{ $name }” with its { $objects } objects? Undo brings it back.
}
editor-tool-object = Object
editor-library = Library
editor-library-search = Search objects
editor-x = x
editor-y = y
editor-z = z (above floor)
editor-yaw = Rotation
editor-depth = Depth
obj-box = Box
obj-cylinder = Cylinder
obj-preset-sofa_2 = Sofa, 2 seats
obj-preset-sofa_3 = Sofa, 3 seats
obj-preset-sofa_l_left = Corner sofa, chaise left
obj-preset-sofa_l_right = Corner sofa, chaise right
obj-preset-sofa_u = U sofa
obj-preset-armchair = Armchair
obj-preset-coffee_table = Coffee table
obj-preset-tv_lowboard = TV lowboard
obj-preset-tv = TV
obj-preset-rug = Rug
obj-preset-plant = Plant
obj-preset-bed_single = Single bed
obj-preset-bed_double = Double bed
obj-preset-bed_box = Box-spring bed
obj-preset-nightstand = Nightstand
obj-preset-wardrobe = Wardrobe
obj-preset-kitchen_run = Kitchen run
obj-preset-kitchen_l = L kitchen
obj-preset-kitchen_island = Kitchen island
obj-preset-fridge = Fridge
obj-preset-hob = Hob
obj-preset-sink = Sink
obj-preset-dining_table = Dining table
obj-preset-dining_table_round = Round dining table
obj-preset-chair = Chair
obj-preset-bathtub = Bathtub
obj-preset-shower = Shower
obj-preset-toilet = Toilet
obj-preset-washbasin = Washbasin
obj-preset-desk = Desk
obj-preset-office_chair = Office chair
obj-preset-shelf = Shelf
obj-preset-server = Server / rack
obj-preset-pendant = Pendant
obj-preset-ceiling_panel = Ceiling panel
obj-preset-spot = Spot
obj-preset-floor_lamp_slim = Floor lamp, slim
obj-preset-table_globe = Table globe
obj-preset-light_bar = Light bar
obj-preset-light_strip = Light strip
obj-preset-table_lamp_bloom = Table lamp, bloom
obj-preset-speaker_compact = Speaker compact
obj-preset-speaker_tall = Speaker tall
obj-preset-speaker_wide = Speaker wide
obj-preset-soundbar = Soundbar
obj-preset-subwoofer = Subwoofer
obj-preset-speaker_portable = Speaker portable
obj-preset-sensor_temp = Temperature sensor
obj-preset-sensor_motion = Motion sensor
obj-preset-contact = Contact
obj-preset-smoke = Smoke detector
obj-preset-thermostat = Thermostat
obj-preset-blind = Blind
obj-preset-garage_door = Garage door
obj-preset-fan = Fan
obj-preset-lock = Lock
lib-group-basic = Basic
lib-group-living = Living
lib-group-sleeping = Sleeping
lib-group-kitchen = Kitchen
lib-group-bath = Bath
lib-group-work = Work
lib-group-lamps = Lamps
lib-group-audio = Audio
lib-group-sensors = Sensors
lib-group-devices = Devices
editor-look = Look
editor-look-default = Default for the kind
obj-lamp-ceiling = Ceiling lamp
obj-lamp-pendant = Pendant lamp
obj-lamp-floor = Floor lamp
obj-lamp-table = Table lamp
obj-lamp-spot = Spot
obj-lamp-strip = LED strip
obj-lamp-generic = Lamp
obj-sensor-climate = Climate sensor
obj-sensor-contact = Contact sensor
obj-sensor-presence = Presence sensor
obj-sensor-generic = Sensor
obj-sensor-station = Station
obj-camera = Camera
obj-appliance-washer = Washing machine
obj-appliance-dryer = Dryer
obj-appliance-dishwasher = Dishwasher
obj-appliance-oven = Oven
obj-vacuum = Robot vacuum
obj-stairs = Stairs
editor-redraw-strip = Redraw strip
editor-entity = Entity
picker-title = Choose entity
picker-search = Search name, id or domain
picker-loading = Loading entities …
picker-fallback = The HA registry is not readable with this token; showing the state list.
picker-none = (none)
picker-choose = Choose …
picker-suggested = Suggested
picker-others = All others
editor-unsaved = unsaved
editor-save-hint = Ctrl/Cmd+S saves; leaving the editor (E) saves too.
touch-edit = Edit
touch-pin-title = Enter PIN
touch-pin-setup = Touch editor PIN
touch-pin-rules = 4 to 8 digits. The touch editor can move objects and assign entities.
touch-pin-save = Save PIN
touch-pin-wrong = Wrong PIN.
touch-pin-missing = No PIN is set. Set one in the desktop editor (Touch PIN).
touch-pin-saved = PIN saved.
touch-pin-bad = The PIN must be 4 to 8 digits.
editor-touch-pin = Touch PIN …
walls-auto = Walls auto
walls-high = High
walls-low = Low
view-exploded = Exploded
view-roof = Roof
view-media-bar = Media controls
view-roof-hint = Shows the roof when all walls are high
markers-title = Markers
markers-none = None
markers-important = Important
markers-all = All

heat-title = Heatmap
heat-off = Off
heat-temperature = Temperature
heat-humidity = Humidity
heat-co2 = CO₂
heat-power = Power
heat-signal = Wi-Fi signal
heat-illuminance = Brightness
heat-pm25 = Fine dust PM2.5
heat-pm10 = Fine dust PM10
heat-noise = Noise
heat-battery = Battery
heat-moisture = Moisture
heat-more = More sources
heat-sensor-other = Sensors: { $kind }
heat-no-sources-other = No room or measuring point has a sensor of this kind any more.

views-title = Views
views-save = Save view
views-home = Home view of this floor
import-button = Import …
import-title = Import a Sweet Home 3D file
import-empty = No .sh3 files here. Plug in a USB stick.
import-report = Imported. Walls: { $walls }, doors and windows: { $openings }, rooms: { $rooms }, objects: { $objects }, skipped: { $skipped }. Save with Ctrl/Cmd+S.
touch-pin-wait = Too many wrong PINs. Try again in a minute.
devices-button = Devices …
devices-title = Paired devices
devices-loading = Loading …
devices-none = No device is paired yet.
devices-revoke = Revoke
devices-revoke-confirm = Really revoke
devices-all = All devices
devices-add = Add a device
devices-add-title = Pair a new device
devices-add-hint = Pick the role the new device gets. You get a one-time code: enter it on the device or scan the QR code with a phone.
devices-role-viewer-hint = Sees the house and every state. Cannot switch anything.
devices-role-controller-hint = Switches lights, covers and media. No settings, no house edits.
devices-role-admin-hint = Everything, including hub settings, devices and the house editor.
devices-create-code = Create code
devices-code-again = New code
devices-code-title = Pairing code · { $role }
devices-code-for = For a device with the role { $role }. Enter it on the new device.
devices-copy = Copy code
devices-pair = Pair a device
devices-just-now = just now
devices-min-ago = { $n ->
    [one] 1 minute ago
   *[other] { $n } min ago
}
devices-h-ago = { $n ->
    [one] 1 hour ago
   *[other] { $n } h ago
}
devices-days-ago = { $n ->
    [one] yesterday
   *[other] { $n } days ago
}
role-viewer = Viewer
role-controller = Controller
role-admin = Admin
devices-fingerprint = Native clients show this certificate fingerprint while pairing; it must match:
house-conflict = Someone else saved the house first. Your version was saved as { $path }; the current house is shown.
house-conflict-lost = Someone else saved the house first, and your version could not be exported: { $error }
hub-settings-button = Hub …
hub-settings-title = Hub settings
hub-settings-ha-url = Home Assistant URL
hub-settings-token = Access token
hub-settings-token-stored = stored on the hub
hub-settings-token-missing = not set
hub-settings-theme-mode = Theme mode
hub-settings-theme-auto = Auto (sun)
hub-settings-theme-dark-mode = Dark
hub-settings-theme-light-mode = Light
hub-settings-theme-dark = Dark theme
hub-settings-theme-light = Light theme
hub-settings-theme-builtin = Built-in
hub-settings-port = Port
hub-settings-web = Web client
hub-settings-port-hint = A new port takes effect after the hub restarts.
hub-settings-house = Active house
hub-settings-house-other = (a file outside the houses folder)
hub-settings-house-hint = Every device shows the chosen house at once.
hub-settings-section-themes = Themes
hub-settings-theme-mode-hint = Auto switches at sunrise and sunset.
hub-settings-section-server = Server
hub-settings-web-hint = Serves the web client to browsers.
hub-settings-section-access = Home Assistant access
hub-settings-save = Save
hub-settings-bad-port = The port must be a number from 1 to 65535.
hub-settings-new-token = New access token
hub-settings-insecure = Credentials can only be entered over HTTPS or on the hub machine itself (plain HTTP would send the token unencrypted).
credentials-stored = The Home Assistant credentials were stored; reconnecting.
credentials-refused = The hub refused the credentials: { $error }
pairing-title = Pair with the hub
pairing-compare = Compare this certificate fingerprint with the line the hub shows next to its pairing code. Pair only if they match:
pairing-code = Pairing code
pairing-name = Name of this device
pairing-pair = Pair
protocol-mismatch = The hub speaks another protocol version: { $error }. Update floorlight on this device or on the hub.
tab-3d = 3D
tab-dashboard = Dashboard
dash-eyebrow = { $n ->
    [one] Server dashboard · 1 server
   *[other] Server dashboards · { $n } servers
}
dash-live = Live
dash-warnings = { $n ->
    [one] 1 warning · { $what }
   *[other] { $n } warnings · { $what }
}
dash-thresholds = Thresholds
dash-cpu-24h = CPU · 24 h
dash-legend = Mean · min–max
dash-legend-warn = Mean · min–max · warning { $v }
dash-storage = Storage per mount
dash-warn-at = Warning from { $v }
dash-services = Services
dash-services-note = { $up } running · { $down } stopped
dash-col-service = Service
dash-col-status = Status
dash-col-uptime = Uptime
dash-svc-up = Running
dash-svc-down = Stopped
dash-svc-unknown = Unknown
dash-network = Network
dash-received = Received
dash-sent = Sent
dash-load-sub = 1 / 5 / 15 min
dash-uptime-sub = since the last restart
dash-footer = History in RAM · 1-minute resolution · Source: { $source }
dash-empty = No servers configured yet. Add one in the editor under Dashboards.
dash-no-tiles = No tiles configured for this server.
dash-no-history = No 24 h history available yet.
dash-metric-cpu = CPU
dash-metric-load = Load
dash-metric-temp = Temperature
dash-metric-ram = RAM
dash-metric-disk = Disk
dash-metric-net-rx = Net RX
dash-metric-net-tx = Net TX
dash-metric-uptime = Uptime
dash-metric-services = Services
dash-metric-generic = Sensor
dash-setup-button = Dashboards …
dash-setup-title = Server dashboards
dash-setup-add-device = Add from HA device:
dash-setup-add = Add
dash-setup-refresh = Refresh
dash-setup-empty = No servers yet. Pick an HA device above to add one.
dash-setup-server-name = Name
dash-setup-remove-server = Remove server
dash-setup-warn = Warn
dash-setup-crit = Crit
dash-setup-add-generic = Add generic sensor:
editor-server = Server dashboard

# Quality presets (P5.3.2)
settings-quality = Quality
settings-quality-auto = Auto
settings-quality-low = Low
settings-quality-mobile = Mobile
settings-quality-medium = Medium
settings-quality-high = High
settings-quality-ultra = Ultra
hud-quality = Quality
hud-dpr = Scene DPR

# sensor objects (P5.F.2)
sensor-no-history = No history yet

# heatmap without sources (P5.F.3)
heat-no-sources-temperature = No room has a temperature sensor. Place a sensor object in a room or bind one in the room's settings.
heat-no-sources-humidity = No room has a humidity sensor. Place a sensor object in a room or bind one in the room's settings.
heat-no-sources-co2 = No room has a CO₂ sensor. Place a sensor object in a room or bind one in the room's settings.

# object list (P5.F.5)
list-eyebrow = { $n ->
    [one] Objects · 1 object
   *[other] Objects · { $n } objects
}
first-run-title = Welcome to floorlight
first-run-hint = No house and no Home Assistant yet. Choose how to start.
first-run-hub = Connect to a hub
first-run-hub-hint = This device shows the house of a floorlight hub on the network.
first-run-ha = Connect Home Assistant
first-run-ha-hint = With its address and a sign-in; the devices then show in the editor.
first-run-import = Import a house
first-run-import-hint = A Sweet Home 3D plan or a floorlight house (.ron). A backup file (.floorlight) goes in Settings → Backup file.
first-run-setup-title = Set up your house
first-run-setup-hint = Home Assistant is connected. Draw the house or import a plan; the devices come from Home Assistant.
first-run-draw = Draw the house
first-run-draw-hint = Rooms, walls and openings in the editor, then place the devices.
list-title = List
list-unplaced = Unplaced
list-show-3d = Show in 3D
list-no-room = No room
list-outdoors = Outdoors
list-device-unplaced-pill = Unplaced
list-objects = Objects
list-filter = Search …
list-empty = No objects yet. Place devices in the editor (E).
list-no-match = Nothing matches.
list-button = Objects
list-loading = Loading the Home Assistant entities …
list-admin-only = Only an admin device can load the Home Assistant entities.
list-no-devices = Home Assistant did not send its device registry; choose entities directly.
panel-entity-missing = { $entity } is not available in Home Assistant.

# settings window (P6.1.1)
settings-title = Settings
settings-button = Settings
settings-tab-device = This device
settings-tab-ha = Home Assistant
settings-tab-hub = Hub
settings-tab-devices = Devices
settings-role = Role
settings-hub = Hub
settings-hub-status = Hub status
settings-hub-reachable = connected
settings-hub-unreachable = not reachable
settings-version = Version
settings-version-app = { $app }
settings-version-mismatch = this app { $app }, hub { $hub } – update both to the same version
settings-language = Language
settings-language-system = System
settings-markers = Markers
settings-label-distance = Room names from
settings-default-view = Default view
settings-default-view-home = Home view of the house
settings-bottom-bars = Bottom bars
settings-media-bar = Media bar
settings-media-bar-hint = The player at the bottom of the 3D view while something plays.
settings-media-pin = Pinned player
settings-media-pin-hint = Always show this player while it plays or is paused.
settings-media-pin-auto = Automatic (last started)
hub-settings-quick = Quick access
hub-settings-section-announce = Announcements
hub-settings-tts = Voice
hub-settings-tts-hint = The Home Assistant TTS engine that speaks alerts on the speakers.
hub-settings-tts-auto = Automatic (first engine)
hub-settings-tts-language = Language
hub-settings-tts-language-hint = The language the voice speaks. Automatic uses each device's language in the voice's usual variant.
hub-settings-tts-language-auto = Automatic (device language)
hub-settings-tts-language-search = Search languages
hub-settings-tts-language-common = Common
hub-settings-tts-language-all = All languages
hub-settings-tts-language-none = No language matches.
hub-settings-tts-language-unknown = Home Assistant has not listed this voice's languages.
hub-settings-quick-hint = The chips at the bottom of the 3D view on every device that follows the hub (1–10: toggles, scenes, scripts, buttons, selects).
settings-quick = Quick access
settings-quick-hint = The chips at the bottom of the 3D view.
settings-quick-hub = Hub list
settings-quick-hidden = Hidden
settings-quick-own = Own list
quick-add = Add …
quick-remove = Remove
quick-full = Ten entries: remove one to add another.
settings-osk = On-screen keyboard
settings-osk-auto = Automatic
settings-osk-always = Always
settings-osk-never = Never
settings-startup = Start
settings-startup-role = Start as
settings-startup-hub = Hub address
settings-kiosk = Kiosk
settings-kiosk-home = Back home after
settings-kiosk-dim = Dim after
settings-kiosk-dim-level = Dimmed brightness
settings-kiosk-night = Screen off at night
settings-group-local = Local
settings-group-hub = Hub-wide · Admin
settings-tab-device-hint = Applies to this device only. Other devices on the hub keep their own values.
settings-tab-ha-hint = The hub's connection to Home Assistant.
settings-tab-hub-hint = Applies to every device on the hub.
settings-tab-defaults = Defaults
settings-tab-defaults-hint = What every device uses until it picks its own value. Admins can lock single fields per device under Devices.
settings-tab-devices-hint = Every device: its settings, locks and actions; new pairing codes.
settings-tab-backups-hint = Automatic backups of the house.
settings-tab-bundle-hint = House, settings and themes in one file.
settings-section-display = Display
settings-section-input = Input & security
settings-language-hint = System follows the device's language.
settings-quality-hint = Auto adapts shadows and anti-aliasing to the frame rate.
settings-markers-hint = Which device overlays float over the model.
settings-label-distance-hint = Camera distance from which room names show.
settings-motion = Motion
settings-motion-hint = How much the interface animates; always reduced at quality Low.
settings-motion-subtle = Subtle
settings-motion-expressive = Expressive
settings-motion-reduced = Reduced
settings-default-view-hint = Where the camera goes at start and when the kiosk returns.
settings-location-room = Location room
settings-location-room-none = None
settings-location-room-hint = The room this screen is in: the camera starts there, the kiosk returns there and its devices lead the quick access pill.
settings-ui-scale = UI size
settings-ui-scale-hint = Makes buttons and text on this screen larger or smaller; the 3D view stays sharp.
settings-hidden-floors = Hidden floors
settings-hidden-rooms = Hidden rooms
settings-hidden-none = None
settings-hidden-hint = Not shown on this screen: not drawn, not in lists, search, quick access or notifications. Only a display filter, not a permission.
settings-section-announce = Announcements
settings-announce = Announce alerts
settings-announce-hint = Home Assistant speaks new alerts on a speaker, also while this device is off.
settings-announce-speaker = Speaker
settings-announce-speaker-hint = Automatic: the player in this device's room, else one in the Home Assistant area with the room's name.
settings-announce-speaker-auto = Automatic (room)
settings-announce-min = Announce from
settings-announce-min-hint = The least severe alert that is spoken.
settings-announce-min-warning = Warnings
settings-announce-min-critical = Critical only
settings-announce-quiet = Quiet hours
settings-announce-quiet-hint = No announcements in this window.
settings-announce-quiet-night = Kiosk night
settings-announce-quiet-own = Own window
settings-announce-test = Test announcement
settings-announce-test-hint = Plays a short text on this device's speaker.
settings-announce-test-button = Play test
settings-announce-test-pending = Sent, waiting for Home Assistant …
settings-announce-test-played = Home Assistant played it.
settings-announce-test-refused = Not now: one test per 10 seconds.
settings-announce-test-no-speaker = No speaker found for this device, or Home Assistant has no voice. Pick a speaker above.
settings-announce-test-failed = Home Assistant did not play it
settings-alert-show = Notifications
settings-alert-show-all = All
settings-alert-show-warning = Warnings
settings-alert-show-none = None
settings-alert-show-hint = Which alerts this screen shows: the bell, its list, the title line and the warning colour of callouts.
settings-osk-hint = Automatic shows it in kiosk mode and with touch input.
settings-device-name = Device name
settings-device-name-hint = Empty: the computer's name.
settings-kiosk-night-hint = From–to, for example 22:00-06:00; empty: never.
settings-kiosk-orbit = Screensaver turn after
settings-kiosk-orbit-hint = The house turns slowly after this idle time until someone touches the screen; it stops when the screen dims.
settings-kiosk-orbit-off = Off
settings-version-mismatch-hint = Please update the app and the hub to the same version.
settings-dirty = Unsaved changes
settings-discard = Discard
settings-leave-title = Save changes?
settings-leave-body = You have unsaved changes on “{ $page }”. They are lost if you discard them.
settings-cancel = Cancel
field-default = Default ({ $value })
field-locked = Locked by an admin
field-use-default = Use default
settings-reset-defaults = Reset to defaults
settings-reset-title = Reset this device?
settings-reset-body = Every setting this device changed follows the defaults again. The device name stays.
settings-reset-confirm = Reset
hub-settings-alerts = Notifications
hub-settings-alert-open = Door or window open after
hub-settings-alert-unavailable = Unavailable after
hub-settings-alert-battery = Battery below
settings-ha-connected = Connected
settings-ha-addon = Through the Home Assistant add-on (Supervisor). No sign-in needed.
settings-ha-connecting = Connecting …
settings-ha-auth-failed = Sign-in refused
settings-ha-offline = Not connected
settings-ha-info = { $n ->
    [one] HA { $version } · 1 entity
   *[other] HA { $version } · { $n } entities
}
settings-save = Save
settings-restart = Restart now
settings-restart-needed = The new start role takes effect after a restart.
settings-import-theme = Import theme …
settings-theme-imported = Theme imported.
settings-err-dim-before-home = Dimming must come after the return to the start view.
settings-err-dim-level = The dimmed brightness must be between 5 and 100 %.
settings-err-hub-address = Enter the hub as host or host:port.
settings-err-night = Enter the night as from-to, for example 22:00-06:00.
settings-err-language = Unknown language.
settings-err-orbit = The screensaver turn starts after 10 to 3600 seconds.
settings-err-store = The settings could not be saved.
profile-conflict = Settings were changed by an admin; this device shows the new ones.
role-standalone = Standalone
role-hub = Hub (no window)
role-hub-app = Hub with app
role-client = Client of a hub
role-web = Browser
settings-dashboards = Dashboards and thresholds …

# bundles (P6.1.2)
settings-tab-bundle = Backup file
bundle-export = Export everything to a .floorlight file
bundle-export-row = Backup file
bundle-export-row-hint = Houses, settings and themes in one .floorlight file.
bundle-import-row = Restore from a file
bundle-import-row-hint = Shows what changes before anything is applied.
bundle-include-credentials = Include credentials (HA token, hub pairing)
bundle-secrets-warning = Anyone with this file can control your home. Keep it safe.
bundle-secrets-insecure = Credentials need a secure connection (HTTPS or this device) and are left out here.
bundle-export-button = Export …
bundle-import = Import a .floorlight file
bundle-import-button = Choose file …
bundle-from-version = Written by floorlight { $version }
bundle-houses-new = New houses:
bundle-themes-new = New themes:
bundle-themes-kept = Themes kept (they exist):
bundle-config-changes = Changed settings:
bundle-apply = Apply

# backups (P6.1.3)
settings-tab-backups = Backups
backups-hint = Before every save the house is backed up (last 20, one per day for 14 days, 50 MB at most).
backups-none = No backups yet.
backups-kind-rolling = before a save
backups-kind-daily = daily
backups-kind-migration = before an update
backups-restore = Restore
backups-restore-confirm = Really restore (the current house is backed up)

# HA login (P6.2.1)
ha-login-title = Sign in to Home Assistant
ha-login-user = Username
ha-login-password = Password
ha-login-sign-in = Sign in
ha-login-mfa = Enter the code from { $module }.
ha-login-confirm = Confirm
ha-login-done = Signed in. floorlight renews the access on its own.
ha-login-or-token = Or store a long-lived access token below.
ha-login-failed-invalid-auth = Wrong username or password.
ha-login-failed-invalid-code = Wrong code.
ha-login-failed-aborted = Home Assistant ended the sign-in. Try again.
ha-login-failed-network = Home Assistant is not reachable at this address.
ha-login-failed-http = Home Assistant answered with an error.
ha-login-failed-unexpected = Home Assistant answered in an unexpected way.
ha-login-failed-busy = A sign-in is already running.
ha-login-failed-insecure-transport = Signing in needs a secure connection (HTTPS or this device).
ha-login-failed-invalid-url = The address must start with ws:// or wss://.
ha-login-failed-write-failed = The sign-in could not be stored.
ha-login-failed-expired = Signed out of Home Assistant. Sign in again.
ha-login-failed-no-login = No sign-in is waiting for a code.
settings-keyring = Secrets
settings-keyring-hint = Keep the Home Assistant token in the system keychain
# on-screen keyboard (P6.3.1)
osk-shift = Shift
osk-backspace = Backspace
osk-enter = Enter
osk-space = space
osk-close = Close the keyboard

# messages without a key of their own (P6.4.1)
error-detail = Something went wrong: { $detail }
touch-pin-unsupported = This device has no touch editor.
demo-cannot-save = The demo cannot save. Connect to a hub.
dash-threshold-warn = warning from { $v }
dash-threshold-crit = critical from { $v }
list-devices = Devices
list-device-unplaced = Not placed in the house yet: place it in the editor (E).
devices-qr = Or scan it with a phone:
devices-this = This device
devices-online = Online
devices-never-seen = Never seen
devices-first-user = first used by { $user }
devices-open = Open
devices-remove = Remove
devices-remove-confirm = Really remove
devices-actions = Actions
devices-identify = Identify
devices-reload = Reload
devices-copy-from = Copy from …
devices-rename = Name
devices-rename-do = Rename
devices-reset-confirm = Really reset
devices-remove-device = Remove device
devices-identify-label = Find the screen
devices-identify-hint = Shows the device's name on its screen for 5 s.
devices-reload-label = Reload the screen
devices-reload-hint = The device fetches the house and its settings again.
devices-copy-from-label = Copy settings from
devices-copy-from-hint = Takes another device's own values. Name, room and locks stay.
devices-rename-hint = Shown in this list and in the device's header.
devices-danger = Reset and remove
devices-reset-hint = Drops the device's own values. It then follows the defaults.
devices-reset = Reset
devices-remove-hint = The hub forgets the device and its settings.
field-lock = Lock
field-lock-on = Locked
identify-title = This screen is

## Server messages (phase 6 review I5)
bundle-note-backup = The previous { $file } was kept as a backup.
bundle-note-house = House imported as { $file }.
bundle-note-theme = Theme { $file } imported.
bundle-note-theme-kept = Theme { $file } exists already and was kept.
bundle-note-hub = Hub settings imported.
bundle-note-settings = Settings imported.
bundle-note-credentials = Credentials imported.
bundle-note-credentials-skipped = Credentials skipped (tick "Include credentials" to import them).
bundle-note-credentials-insecure = Credentials left out: this connection is not secure.
bundle-note-ignored = Ignored { $file }.
bundle-note-restart = Restart floorlight to use the imported settings.
bundle-note-reloaded = The imported hub settings and credentials are in use.
bundle-error-not-bundle = This is not a .floorlight bundle.
bundle-error-no-manifest = The bundle has no manifest.
bundle-error-newer-format = The bundle has format { $format }; this version reads format { $supported }. Update floorlight.
bundle-error-unsafe-path = The bundle contains an unsafe path ({ $file }) and was refused.
bundle-error-too-large = { $file } in the bundle is too large.
bundle-error-invalid = The bundle is damaged.
bundle-error-invalid-file = { $file } in the bundle is not valid; nothing was imported.
bundle-error-write = The files could not be written (see the hub's log).
bundle-error-export = The export failed (see the hub's log).
bundle-error-no-config = This hub has no configuration folder.
bundle-error-upload-too-large = The file is larger than { $mib } MiB and cannot be sent.
theme-error-too-large = The theme file is larger than { $kib } KiB.
theme-error-invalid = The theme file is not valid: { $detail }
theme-error-builtin = "{ $name }" is the name of a built-in theme.
theme-error-write = The theme could not be saved (see the hub's log).
theme-error-no-config = This hub has no configuration folder.
backup-restore-failed = This backup could not be restored (see the hub's log).
house-unknown = There is no house "{ $name }" in the houses folder.
house-switch-failed = The house "{ $name }" could not be opened (see the hub's log).
error-unknown = Something went wrong.

## Phase 7 device kinds
cover-open = Open
cover-close = Close
cover-stop = Stop
cover-position = Position
tap-confirm = { $name }: { $action }?
fan-speed = Speed
fan-preset = Preset
climate-current = Now { $value }
climate-target = Target temperature
climate-mode = Mode
climate-mode-off = Off
climate-mode-heat = Heat
climate-mode-cool = Cool
climate-mode-heat-cool = Heat and cool
climate-mode-auto = Auto
climate-mode-dry = Dry
climate-mode-fan-only = Fan only
lock-lock = Lock
lock-unlock = Unlock
trigger-run = Run
triggers-title = Triggers
triggers-add = Add
triggers-hint = Scenes, scripts and buttons for the bar at the top.
presence-targets = Radar targets: { $count }
presence-fill = Fill targets
presence-fill-hint = ESPHome LD2450: the entity name before _target_1_x, e.g. sensor.hall_radar
editor-occupancy = Occupancy
list-assign-hint = Click a device to assign it to { $object }.
elevation-open = Wall view
elevation-title = Wall view
elevation-hint = Drag a door or window to move it, its right edge for the width, its top edge for the height.
tap-confirm-run = Run

## Phase 8 navigation and shell
nav-3d = 3D view
nav-dashboard = Dashboard
nav-list = List
nav-editor = Editor
nav-theme = Theme
nav-settings = Settings
nav-search-hint = Search devices, rooms and entities
nav-ha-label = Home Assistant
nav-conn-connected = Connected to Home Assistant
nav-theme-dark = Dark
nav-theme-light = Light
nav-theme-all = Settings → Hub
nav-role-admin = Admin
nav-role-controller = Controller
nav-role-viewer = Viewer
nav-version-mismatch = Hub { $hub } / { $client }
editor-leave-title = Unsaved changes
editor-leave-body = Save your changes before leaving the editor?
editor-leave-save = Save and leave
editor-leave-discard = Discard

## Phase 8 3D view chrome
chrome-floor-head = Floor
chrome-walls-head = Walls
chrome-walls-auto = Auto
chrome-all-floors = All floors
chrome-rooms-count = { $count ->
    [1] 1 room
   *[other] { $count } rooms
}
chrome-outdoor-count = { $count ->
    [1] 1 outdoor area
   *[other] { $count } outdoor areas
}
chrome-live = Live
chrome-offline = Offline
chrome-lamps-on = { $on } of { $total } lamps on
chrome-tool-zoom-in = Zoom in
chrome-tool-zoom-out = Zoom out
chrome-tool-north = North
chrome-tool-home = Home view
chrome-tool-walls = Walls
chrome-tool-layers = Layers
chrome-sun-status = Sun · Azimuth { $az }° · Altitude { $alt }°
chrome-hint = Tap toggles · long press opens details
editor-more = More
theme-locked = Theme locked by an admin on this device

## Room control (1.3)
room-sheet-sub = Room
room-power-now = Now { $power }
room-all-off = All off
room-all-on = All on
room-brightness = Brightness
room-covers-open = Open blinds
room-covers-close = Close blinds
room-scenes = Scenes
room-group-lights = Lights
room-group-covers = Blinds
room-group-climate = Climate
room-group-media = Media
room-group-switches = Switches
room-group-sensors = Sensors

## Direct manipulation (1.3)
adjust-brightness = Brightness
adjust-position = Position

## Cameras (1.3)
camera-loading = Loading the picture …
camera-unavailable = No picture from this camera.
camera-refresh-hint = A new picture every 10 seconds while this panel is open.

## Energy (1.3)
energy-title = Energy
energy-home = Home
energy-solar = Solar
energy-grid = Grid
energy-battery = Battery
energy-import = import
energy-export = export
energy-charging = charging
energy-discharging = discharging
energy-self-supply = { $pct } % from solar and battery

## Appliances (1.3)
appliance-running = Running
appliance-idle = Not running

## Vacuum (1.3)
vacuum-cleaning = Cleaning
vacuum-returning = Returning
vacuum-docked = Docked
vacuum-paused = Paused
vacuum-idle = Idle
vacuum-error = Error
vacuum-unknown = Unknown
vacuum-start = Start
vacuum-pause = Pause
vacuum-dock = Back to dock
vacuum-clean-room = Clean this room

## Floor-plan underlay (1.3)
underlay-title = Floor plan under “{ $name }”
underlay-hint = Import a drawing or photo of the floor plan (PNG or JPEG) and trace over it.
underlay-import = Import floor plan …
underlay-opacity = Opacity
underlay-rotation = Rotation
underlay-lock = Locked
underlay-calibrate = Calibrate
underlay-remove = Remove
underlay-calibrate-first = Click the first of two points whose distance you know.
underlay-calibrate-second = Click the second point.
underlay-calibrate-distance = Enter the real distance between the two points.
underlay-distance = Distance
underlay-apply = Apply scale
underlay-error-too-large = The image is larger than 8 MiB.
underlay-error-not-image = This file is not a PNG or JPEG image.
underlay-error-demo = The demo cannot store images.
underlay-error-failed = The hub could not store the image.

## Plan check (ADR 0063)
check-title = Plan check
check-ok = No problems in the floor plan.
check-crossing = Two walls cross each other.
check-node-on-wall = A point lies on a wall without splitting it.
check-overlap = Two rooms or outdoor areas overlap.
check-merge = Two walls continue straight and could be one wall.
check-zero = A wall is shorter than 1 cm.
check-duplicate = Two walls join the same points.
check-unknown-node = A wall or room names a point that does not exist.
check-show = Show
check-coincident = Two points sit on the same spot but are not joined.
check-overlap-walls = Two walls lie on top of each other.
