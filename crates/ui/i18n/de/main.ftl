# Verbindungsbanner
conn-connecting = Verbinde mit Home Assistant …
conn-reconnecting = Verbindung verloren. Neuer Versuch ({ $attempt }) …
conn-cert-changed = Das Zertifikat des Hubs hat sich geändert. Bitte dieses Gerät neu koppeln (floorlight pair).
conn-auth-failed = Home Assistant hat den Zugang abgelehnt. Melde dich unter Einstellungen → Home Assistant neu an.
conn-disconnected = Keine Verbindung zu Home Assistant.
conn-note-paused = Bedienung pausiert
conn-retry-in = in { $s } s
conn-open-settings = Einstellungen öffnen
conn-repair = Neu koppeln

# Debug-HUD (F3)
hud-fps = FPS
hud-p95 = Frame p95
hud-ram = RAM
hud-gpu = GPU-Speicher
hud-backend = Grafik

# detail panel
panel-state = Zustand
panel-close = Schließen
panel-kind-light = Lampe
panel-kind-switch = Schalter
panel-kind-onoff = Gerät
panel-kind-contact = Kontakt
panel-kind-cover = Rollladen
panel-kind-climate = Klima
panel-kind-fan = Ventilator
panel-kind-lock = Schloss
panel-kind-media = Medien
panel-kind-trigger = Auslöser
panel-kind-generic = Sensor
panel-position = { $kind } { $pos } von { $total }
panel-in-room = Im Raum · { $room }
panel-changed-now = Gerade geändert
panel-changed-min = { $n ->
    [one] Geändert vor 1 Min.
   *[other] Geändert vor { $n } Min.
}
panel-changed-h = { $n ->
    [one] Geändert vor 1 Std.
   *[other] Geändert vor { $n } Std.
}
panel-changed-d = { $n ->
    [one] Geändert vor 1 Tag
   *[other] Geändert vor { $n } Tagen
}
panel-next = Nächstes
panel-prev = Vorheriges
panel-cap-dimmable = dimmbar
panel-cap-color-temp = Farbtemperatur
panel-cap-color = Farbe
panel-state-on = An
panel-state-off = Aus
panel-state-open = Offen
panel-state-closed = Geschlossen
panel-state-unavailable = Nicht verfügbar
panel-state-playing = Spielt
panel-state-paused = Pausiert
panel-state-idle = Bereit
panel-state-standby = Standby
panel-state-clear-night = Klare Nacht
panel-state-cloudy = Bewölkt
panel-state-exceptional = Außergewöhnlich
panel-state-fog = Nebel
panel-state-hail = Hagel
panel-state-lightning = Gewitter
panel-state-lightning-rainy = Gewitter mit Regen
panel-state-partlycloudy = Teilweise bewölkt
panel-state-pouring = Starkregen
panel-state-rainy = Regnerisch
panel-state-snowy = Schnee
panel-state-snowy-rainy = Schneeregen
panel-state-sunny = Sonnig
panel-state-windy = Windig
panel-state-windy-variant = Windig
panel-hint-tap = Tippen auf das Objekt im Modell schaltet auch
panel-kelvin-warm = warm { $k } K
panel-kelvin-cold = kalt { $k } K
panel-color-custom = Eigene Farbe
panel-gone = Diese Entität ist nicht mehr verfügbar.
panel-last-changed = Zuletzt geändert { $time }
panel-turn-on = Einschalten
panel-turn-off = Ausschalten
panel-group = Gruppe
panel-remote = Fernbedienung
panel-volume = Lautstärke
panel-sound = Klang
panel-source = Quelle
media-pill-group = Gruppe
media-pill-source = Quelle
panel-media-previous = Zurück
panel-media-next = Weiter
panel-media-play-pause = Wiedergabe / Pause
panel-remote-up = Hoch
panel-remote-down = Runter
panel-remote-left = Links
panel-remote-right = Rechts
panel-remote-menu = Menü
panel-remote-home = Home
panel-brightness = Helligkeit
panel-color-temp = Farbtemperatur
panel-color = Farbe
ha-disconnected-tooltip = Keine Verbindung zu Home Assistant. Die Bedienung geht wieder, sobald die Verbindung zurück ist.

# editor
editor-title = Editor
editor-view-plan = Grundriss
editor-view-3d = 3D-Vorschau
editor-keys = E schließen · Tab Grundriss/3D · Strg+Z rückgängig · Strg+Umschalt+Z wiederholen
editor-view-3d-short = 3D
editor-view-wall = Wand
editor-wall-view-needs-wall = Wähle zuerst eine Wand, um ihre Wandansicht zu öffnen.
editor-undo = Rückgängig (Strg+Z)
editor-redo = Wiederholen (Strg+Umschalt+Z)
editor-save = Speichern
editor-unsaved-pill = Ungespeichert
editor-inspector = Inspektor
editor-inspector-hint = Wähle eine Wand, eine Tür, ein Fenster oder ein Objekt, um es zu bearbeiten. Doppelklick zwischen Wänden legt einen Raum an.
editor-inspector-hint-touch = Wähle ein Objekt, um es zu verschieben, zu drehen oder zuzuordnen.
editor-count-walls = Wände
editor-count-rooms = Räume
editor-count-outdoor = Außenbereiche
editor-count-objects = Objekte
editor-wall = Wand
editor-node = Ecke
editor-length = Länge
editor-tool-select = Auswahl
editor-tool-wall = Wand (W)
editor-thickness = Dicke
editor-overlay = Karte
editor-overlay-always = Immer
editor-overlay-when-active = Wenn aktiv
editor-overlay-never = Nie
editor-room-switch = Bei „Alles an“ / „Alles aus“
editor-room-switch-hint = Aus für Geräte, die anbleiben müssen, etwa Kühlschrank oder Server.
station-panel-title = Station
station-incidents = { $n ->
    [one] { $n } offener Vorfall
   *[other] { $n } offene Vorfälle
}
overlay-media-playing = Spielt
overlay-media-paused = Pausiert
overlay-media-idle = Bereit
overlay-media-off = Aus
overlay-server-offline = Offline
card-status-ok = OK
card-status-warn = Warnung
card-status-crit = Kritisch
card-status-offline = Offline
card-delta-hour = { $delta } in 1 h
card-source-data = Datenquelle
card-kind-door = Tür
card-kind-window = Fenster
card-open-for = Offen seit
card-open-dashboard = Dashboard öffnen
card-details = Details
card-hide = Ausblenden
search-group-rooms = Räume
search-group-objects = Objekte
search-group-entities = Entitäten
search-group-pages = Seiten
search-group-actions = Aktionen
search-empty = Nichts gefunden
search-kind-room = Raum
search-kind-page = Seite
search-kind-action = Aktion
search-home-view = Startansicht
alerts-title = Hinweise
alerts-empty = Keine Hinweise
alerts-hide = Auf diesem Gerät ausblenden
alert-open = { $n ->
    [one] { $name } offen seit 1 Min.
   *[other] { $name } offen seit { $n } Min.
}
alert-unavailable = { $n ->
    [one] { $name } nicht erreichbar seit 1 Min.
   *[other] { $name } nicht erreichbar seit { $n } Min.
}
alert-battery = { $name }: Batterie { $v } %
alert-threshold = { $server }: { $name } { $value }
alert-service-down = { $server }: { $name } ausgefallen
announce-open = { $n ->
    [one] Achtung: { $name } offen seit 1 Minute
   *[other] Achtung: { $name } offen seit { $n } Minuten
}
announce-unavailable = { $n ->
    [one] Achtung: { $name } nicht erreichbar seit 1 Minute
   *[other] Achtung: { $name } nicht erreichbar seit { $n } Minuten
}
announce-battery = Achtung: { $name } Batterie bei { $value } Prozent
announce-threshold = Achtung: { $name } steht bei { $value }
announce-test = Dies ist eine Testansage von floorlight
alert-sev-notice = Hinweis
alert-sev-warning = Warnung
alert-sev-critical = Kritisch
chrome-alerts = { $all ->
    [one] 1 Hinweis
   *[other] { $all } Hinweise
}{ $warn ->
    [0] {""}
    [one] , 1 Warnung
   *[other] , { $warn } Warnungen
}
overlay-open-for = { $n ->
    [one] Offen seit 1 Min.
   *[other] Offen seit { $n } Min.
}
station-title = Station binden
station-bind = Station binden …
station-device = Gerät
station-manual = Keine Geräteliste (der Token ist kein Admin): Werte auswählen
station-up = Nach oben
station-order = Angezeigt, in dieser Reihenfolge
station-search = Stationen und Geräte suchen
station-group-hydronode = HydroNode
station-group-weather = Wetterstationen
station-group-other = Weitere Geräte
station-values = Werte
station-weather-temperature = Temperatur
station-weather-humidity = Luftfeuchte
station-weather-pressure = Luftdruck
station-weather-wind_speed = Wind
station-entities = { $n ->
    [one] { $n } Entität
   *[other] { $n } Entitäten
}
editor-remote = Fernbedienung
editor-room-form-title = Raum
editor-room-name = Name
editor-outdoor = Draußen
editor-climate-temperature = Temperatur
editor-climate-humidity = Luftfeuchte
editor-climate-co2 = CO₂
editor-clear = Entfernen
editor-climate-value = Wert
editor-climate-add-value = + Wert
editor-room-title = Neuer Raum
editor-area-title = Neuer Außenbereich
editor-room-default = Raum { $number }
editor-area-default = Außenbereich { $number }
edit-refused-area-crosses = Der Außenbereich kreuzt sich selbst. Klicke seine Ecken der Reihe nach rundherum.
edit-refused-area-too-small = Ein Außenbereich braucht mindestens 3 verschiedene Ecken und eine Fläche.
edit-refused-void-crosses = Der Durchbruch kreuzt sich selbst. Klicke seine Ecken der Reihe nach rundherum.
edit-refused-void-too-small = Ein Durchbruch braucht mindestens 3 verschiedene Ecken und eine Fläche.
edit-refused-void-outside-room = Ein Durchbruch muss in einem Raum liegen.
edit-refused-walls-cross = Wände würden sich kreuzen.
edit-refused-split-hits-opening = Eine Wand kann nicht in einer Tür oder einem Fenster geteilt werden.
edit-refused-last-floor = Das letzte Stockwerk kann nicht gelöscht werden.
edit-refused-not-a-number = Das ist keine Zahl.
edit-refused-look-mismatch = Dieses Aussehen passt nicht zum Objekt.
editor-ok = OK
editor-cancel = Abbrechen
room-not-closed = Dieser Bereich ist nicht geschlossen: die roten Kreise zeigen offene Wandenden.
room-outside = Hier gibt es keinen geschlossenen Bereich.
editor-tool-door = Tür
editor-tool-window = Fenster
editor-tool-area = Außenbereich
editor-tool-void = Deckendurchbruch (Treppenloch)
editor-opening-title = Öffnung
editor-offset = Abstand
editor-width = Breite
editor-height = Höhe
editor-sill = Brüstung
editor-hinge = Anschlag
editor-left = links
editor-right = rechts
editor-swing = Öffnet
editor-window-kind = Typ
editor-window-single = Fenster
editor-window-double = Zweiflügelig
editor-inward = nach innen
editor-outward = nach außen
editor-contact = Kontaktsensor
editor-contact-left = Kontakt (links / beide)
editor-contact-right = Kontakt rechts (optional)
editor-double-contact-hint = Mit einem Sensor öffnen beide Flügel gemeinsam; mit zwei Sensoren öffnet jeder Flügel einzeln.
editor-delete = Löschen
opening-needs-wall = Klicke auf eine Wand, um die Öffnung zu setzen.
floors-all = Alle
floors-up = Nach oben
floors-down = Nach unten
floors-title = Etagen
floors-name = Name
floors-elevation = Höhenlage
floors-height = Raumhöhe
floors-add = Etage hinzufügen
floors-roof-title = Dach über „{ $name }“
floors-roof-none = Keins
floors-roof-flat = Flachdach
floors-roof-gable = Satteldach
floors-roof-hip = Walm
floors-roof-shed = Pult
floors-roof-slope-dir = Steigt nach
floors-roof-pitch = Neigung
floors-roof-ridge = Firstrichtung
floors-roof-overhang = Überstand
floors-roof-thickness = Stärke
floors-default-name = Etage { $number }
floors-delete-title = Etage löschen
editor-floor-delete-confirm = { $objects ->
    [0] „{ $name }“ löschen? Rückgängig holt sie zurück.
    [one] „{ $name }“ mit einem Objekt löschen? Rückgängig holt sie zurück.
   *[other] „{ $name }“ mit { $objects } Objekten löschen? Rückgängig holt sie zurück.
}
editor-tool-object = Objekt
editor-library = Bibliothek
editor-library-search = Objekte suchen
editor-x = x
editor-y = y
editor-z = z (über Boden)
editor-yaw = Drehung
editor-depth = Tiefe
obj-box = Quader
obj-cylinder = Zylinder
obj-preset-sofa_2 = Sofa, 2-Sitzer
obj-preset-sofa_3 = Sofa, 3-Sitzer
obj-preset-sofa_l_left = Ecksofa, Liege links
obj-preset-sofa_l_right = Ecksofa, Liege rechts
obj-preset-sofa_u = Wohnlandschaft U
obj-preset-armchair = Sessel
obj-preset-coffee_table = Couchtisch
obj-preset-tv_lowboard = TV-Lowboard
obj-preset-tv = Fernseher
obj-preset-rug = Teppich
obj-preset-plant = Pflanze
obj-preset-bed_single = Einzelbett
obj-preset-bed_double = Doppelbett
obj-preset-bed_box = Boxspringbett
obj-preset-nightstand = Nachttisch
obj-preset-wardrobe = Kleiderschrank
obj-preset-kitchen_run = Küchenzeile
obj-preset-kitchen_l = L-Küche
obj-preset-kitchen_island = Kochinsel
obj-preset-fridge = Kühlschrank
obj-preset-hob = Kochfeld
obj-preset-sink = Spüle
obj-preset-dining_table = Esstisch
obj-preset-dining_table_round = Esstisch rund
obj-preset-chair = Stuhl
obj-preset-bathtub = Badewanne
obj-preset-shower = Dusche
obj-preset-toilet = WC
obj-preset-washbasin = Waschtisch
obj-preset-desk = Schreibtisch
obj-preset-office_chair = Bürostuhl
obj-preset-shelf = Regal
obj-preset-server = Server / Rack
obj-preset-pendant = Pendelleuchte
obj-preset-ceiling_panel = Deckenpanel
obj-preset-spot = Spot
obj-preset-floor_lamp_slim = Stehlampe, schmal
obj-preset-table_globe = Tischkugel
obj-preset-light_bar = Lichtleiste
obj-preset-light_strip = Lichtstreifen
obj-preset-table_lamp_bloom = Tischlampe, Blüte
obj-preset-speaker_compact = Lautsprecher kompakt
obj-preset-speaker_tall = Standlautsprecher
obj-preset-speaker_wide = Lautsprecher breit
obj-preset-soundbar = Soundbar
obj-preset-subwoofer = Subwoofer
obj-preset-speaker_portable = Lautsprecher mobil
obj-preset-sensor_temp = Temperatursensor
obj-preset-sensor_motion = Bewegungsmelder
obj-preset-contact = Kontakt
obj-preset-smoke = Rauchmelder
obj-preset-thermostat = Thermostat
obj-preset-blind = Rollo
obj-preset-garage_door = Garagentor
obj-preset-fan = Ventilator
obj-preset-lock = Schloss
lib-group-basic = Grundformen
lib-group-living = Wohnen
lib-group-sleeping = Schlafen
lib-group-kitchen = Küche
lib-group-bath = Bad
lib-group-work = Arbeiten
lib-group-lamps = Lampen
lib-group-audio = Audio
lib-group-sensors = Sensoren
lib-group-devices = Geräte
editor-look = Aussehen
editor-look-default = Standard der Art
obj-lamp-ceiling = Deckenlampe
obj-lamp-pendant = Pendelleuchte
obj-lamp-floor = Stehlampe
obj-lamp-table = Tischlampe
obj-lamp-spot = Spot
obj-lamp-strip = LED-Streifen
obj-lamp-generic = Lampe
obj-sensor-climate = Klimasensor
obj-sensor-contact = Kontaktsensor
obj-sensor-presence = Präsenzsensor
obj-sensor-generic = Sensor
obj-sensor-station = Station
obj-camera = Kamera
obj-appliance-washer = Waschmaschine
obj-appliance-dryer = Trockner
obj-appliance-dishwasher = Spülmaschine
obj-appliance-oven = Backofen
obj-vacuum = Saugroboter
obj-stairs = Treppe
editor-redraw-strip = Streifen neu zeichnen
editor-entity = Entität
picker-title = Entität wählen
picker-search = Name, ID oder Domain suchen
picker-loading = Entitäten werden geladen …
picker-fallback = Die HA-Registry ist mit diesem Token nicht lesbar; die Zustandsliste wird gezeigt.
picker-none = (keine)
picker-choose = Wählen …
picker-suggested = Passend
picker-others = Alle anderen
editor-unsaved = ungespeichert
editor-save-hint = Strg/Cmd+S speichert; das Verlassen des Editors (E) speichert ebenfalls.
touch-edit = Bearbeiten
touch-pin-title = PIN eingeben
touch-pin-setup = PIN für den Touch-Editor
touch-pin-rules = 4 bis 8 Ziffern. Der Touch-Editor kann Objekte verschieben und Entitäten zuordnen.
touch-pin-save = PIN speichern
touch-pin-wrong = Falsche PIN.
touch-pin-missing = Keine PIN gesetzt. Lege sie im Desktop-Editor fest (Touch-PIN).
touch-pin-saved = PIN gespeichert.
touch-pin-bad = Die PIN muss 4 bis 8 Ziffern haben.
editor-touch-pin = Touch-PIN …
walls-auto = Wände auto
walls-high = Hoch
walls-low = Niedrig
view-exploded = Explodiert
view-roof = Dach
view-media-bar = Musiksteuerung
view-roof-hint = Zeigt das Dach, wenn alle Wände hoch sind
markers-title = Marker
markers-none = Keine
markers-important = Wichtige
markers-all = Alle

heat-title = Heatmap
heat-off = Aus
heat-temperature = Temperatur
heat-humidity = Luftfeuchte
heat-co2 = CO₂
heat-power = Leistung
heat-signal = WLAN-Signal
heat-illuminance = Helligkeit
heat-pm25 = Feinstaub PM2,5
heat-pm10 = Feinstaub PM10
heat-noise = Lautstärke
heat-battery = Batterie
heat-moisture = Feuchte
heat-more = Weitere Quellen
heat-sensor-other = Sensoren: { $kind }
heat-no-sources-other = Kein Raum und kein Messpunkt hat mehr einen Sensor dieser Art.

views-title = Ansichten
views-save = Ansicht speichern
views-home = Startansicht dieser Etage
import-button = Importieren …
import-title = Sweet-Home-3D-Datei importieren
import-empty = Hier gibt es keine .sh3-Dateien. Stecke einen USB-Stick ein.
import-report = Importiert. Wände: { $walls }, Türen und Fenster: { $openings }, Räume: { $rooms }, Objekte: { $objects }, übersprungen: { $skipped }. Speichern mit Strg/Cmd+S.
touch-pin-wait = Zu viele falsche PINs. Versuche es in einer Minute erneut.
devices-button = Geräte …
devices-title = Gekoppelte Geräte
devices-loading = Wird geladen …
devices-none = Noch kein Gerät gekoppelt.
devices-revoke = Entziehen
devices-revoke-confirm = Wirklich entziehen
devices-all = Alle Geräte
devices-add = Gerät hinzufügen
devices-add-title = Neues Gerät koppeln
devices-add-hint = Wähle die Rolle, die das neue Gerät bekommt. Du erhältst einen Einmal-Code: auf dem Gerät eingeben oder den QR-Code mit dem Handy scannen.
devices-role-viewer-hint = Sieht das Haus und alle Zustände. Kann nichts schalten.
devices-role-controller-hint = Schaltet Licht, Rollos und Medien. Keine Einstellungen, kein Haus-Editor.
devices-role-admin-hint = Alles, auch Hub-Einstellungen, Geräte und den Haus-Editor.
devices-create-code = Code erstellen
devices-code-again = Neuer Code
devices-code-title = Kopplungscode · { $role }
devices-code-for = Für ein Gerät mit der Rolle { $role }. Gib ihn auf dem neuen Gerät ein.
devices-copy = Code kopieren
devices-pair = Gerät koppeln
devices-just-now = gerade eben
devices-min-ago = { $n ->
    [one] vor 1 Minute
   *[other] vor { $n } Min.
}
devices-h-ago = { $n ->
    [one] vor 1 Stunde
   *[other] vor { $n } Std.
}
devices-days-ago = { $n ->
    [one] gestern
   *[other] vor { $n } Tagen
}
role-viewer = Betrachter
role-controller = Bediener
role-admin = Admin
devices-fingerprint = Native Clients zeigen beim Koppeln diesen Zertifikats-Fingerabdruck; er muss übereinstimmen:
house-conflict = Jemand anderes hat das Haus zuerst gespeichert. Deine Version liegt in { $path }; das aktuelle Haus wird angezeigt.
house-conflict-lost = Jemand anderes hat das Haus zuerst gespeichert, und deine Version konnte nicht exportiert werden: { $error }
hub-settings-button = Hub …
hub-settings-title = Hub-Einstellungen
hub-settings-ha-url = Home-Assistant-URL
hub-settings-token = Zugriffstoken
hub-settings-token-stored = auf dem Hub gespeichert
hub-settings-token-missing = nicht gesetzt
hub-settings-theme-mode = Theme-Modus
hub-settings-theme-auto = Automatisch (Sonne)
hub-settings-theme-dark-mode = Dunkel
hub-settings-theme-light-mode = Hell
hub-settings-theme-dark = Dunkles Theme
hub-settings-theme-light = Helles Theme
hub-settings-theme-builtin = Eingebaut
hub-settings-port = Port
hub-settings-web = Web-Client
hub-settings-port-hint = Ein neuer Port gilt nach einem Neustart des Hubs.
hub-settings-house = Aktives Haus
hub-settings-house-other = (eine Datei außerhalb des Häuser-Ordners)
hub-settings-house-hint = Alle Geräte zeigen das gewählte Haus sofort.
hub-settings-section-themes = Themes
hub-settings-theme-mode-hint = Automatisch wechselt bei Sonnenauf- und -untergang.
hub-settings-section-server = Server
hub-settings-web-hint = Liefert den Web-Client im Browser aus.
hub-settings-section-access = Home-Assistant-Zugang
hub-settings-save = Speichern
hub-settings-bad-port = Der Port muss eine Zahl von 1 bis 65535 sein.
hub-settings-new-token = Neues Zugriffstoken
hub-settings-insecure = Zugangsdaten lassen sich nur über HTTPS oder direkt am Hub eingeben (unverschlüsseltes HTTP würde das Token im Klartext senden).
credentials-stored = Die Home-Assistant-Zugangsdaten wurden gespeichert; die Verbindung wird neu aufgebaut.
credentials-refused = Der Hub hat die Zugangsdaten abgelehnt: { $error }
pairing-title = Mit dem Hub koppeln
pairing-compare = Vergleiche diesen Zertifikats-Fingerabdruck mit der Zeile, die der Hub neben seinem Kopplungscode zeigt. Koppeln nur, wenn beide übereinstimmen:
pairing-code = Kopplungscode
pairing-name = Name dieses Geräts
pairing-pair = Koppeln
protocol-mismatch = Der Hub spricht eine andere Protokollversion: { $error }. Aktualisiere floorlight auf diesem Gerät oder auf dem Hub.
tab-3d = 3D
tab-dashboard = Dashboard
dash-eyebrow = { $n ->
    [one] Server-Dashboard · 1 Server
   *[other] Server-Dashboards · { $n } Server
}
dash-live = Live
dash-warnings = { $n ->
    [one] 1 Warnung · { $what }
   *[other] { $n } Warnungen · { $what }
}
dash-thresholds = Schwellwerte
dash-cpu-24h = CPU · 24 h
dash-legend = Mittel · Min–Max
dash-legend-warn = Mittel · Min–Max · Warnung { $v }
dash-storage = Speicher pro Mount
dash-warn-at = Warnung ab { $v }
dash-services = Dienste
dash-services-note = { $up } laufen · { $down } gestoppt
dash-col-service = Dienst
dash-col-status = Status
dash-col-uptime = Laufzeit
dash-svc-up = Läuft
dash-svc-down = Gestoppt
dash-svc-unknown = Unbekannt
dash-network = Netz
dash-received = Empfangen
dash-sent = Gesendet
dash-load-sub = 1 / 5 / 15 Min.
dash-uptime-sub = seit letztem Neustart
dash-footer = Verlauf im RAM · 1-Minuten-Auflösung · Quelle: { $source }
dash-empty = Noch keine Server eingerichtet. Füge im Editor unter Dashboards einen hinzu.
dash-no-tiles = Keine Kacheln für diesen Server eingerichtet.
dash-no-history = Noch kein 24-h-Verlauf vorhanden.
dash-metric-cpu = CPU
dash-metric-load = Last
dash-metric-temp = Temperatur
dash-metric-ram = RAM
dash-metric-disk = Speicher
dash-metric-net-rx = Netz RX
dash-metric-net-tx = Netz TX
dash-metric-uptime = Laufzeit
dash-metric-services = Dienste
dash-metric-generic = Sensor
dash-setup-button = Dashboards …
dash-setup-title = Server-Dashboards
dash-setup-add-device = Aus HA-Gerät hinzufügen:
dash-setup-add = Hinzufügen
dash-setup-refresh = Aktualisieren
dash-setup-empty = Noch keine Server. Wähle oben ein HA-Gerät aus.
dash-setup-server-name = Name
dash-setup-remove-server = Server entfernen
dash-setup-warn = Warnung
dash-setup-crit = Kritisch
dash-setup-add-generic = Weiteren Sensor hinzufügen:
editor-server = Server-Dashboard

# Quality presets (P5.3.2)
settings-quality = Qualität
settings-quality-auto = Automatisch
settings-quality-low = Niedrig
settings-quality-mobile = Mobil
settings-quality-medium = Mittel
settings-quality-high = Hoch
settings-quality-ultra = Ultra
hud-quality = Qualität
hud-dpr = Szenen-DPR

# sensor objects (P5.F.2)
sensor-no-history = Noch kein Verlauf

# heatmap without sources (P5.F.3)
heat-no-sources-temperature = Kein Raum hat einen Temperatursensor. Stelle ein Sensor-Objekt in einen Raum oder binde einen in den Raumeinstellungen.
heat-no-sources-humidity = Kein Raum hat einen Feuchtesensor. Stelle ein Sensor-Objekt in einen Raum oder binde einen in den Raumeinstellungen.
heat-no-sources-co2 = Kein Raum hat einen CO₂-Sensor. Stelle ein Sensor-Objekt in einen Raum oder binde einen in den Raumeinstellungen.

# object list (P5.F.5)
list-eyebrow = { $n ->
    [one] Objekte · 1 Objekt
   *[other] Objekte · { $n } Objekte
}
first-run-title = Willkommen bei floorlight
first-run-hint = Noch kein Haus und kein Home Assistant. Wähle, wie es losgeht.
first-run-hub = Mit einem Hub verbinden
first-run-hub-hint = Dieses Gerät zeigt das Haus eines floorlight-Hubs im Netz.
first-run-ha = Home Assistant verbinden
first-run-ha-hint = Mit Adresse und Anmeldung; die Geräte erscheinen danach im Editor.
first-run-import = Haus importieren
first-run-import-hint = Ein Sweet-Home-3D-Plan oder ein floorlight-Haus (.ron). Eine Sicherungsdatei (.floorlight) kommt unter Einstellungen → Sicherungsdatei.
first-run-setup-title = Richte dein Haus ein
first-run-setup-hint = Home Assistant ist verbunden. Zeichne das Haus oder importiere einen Plan; die Geräte kommen aus Home Assistant.
first-run-draw = Haus zeichnen
first-run-draw-hint = Räume, Wände und Öffnungen im Editor, danach die Geräte platzieren.
list-title = Liste
list-unplaced = Nicht platziert
list-show-3d = In 3D zeigen
list-no-room = Ohne Raum
list-outdoors = Draußen
list-device-unplaced-pill = Nicht platziert
list-objects = Objekte
list-filter = Suchen …
list-empty = Noch keine Objekte. Platziere Geräte im Editor (E).
list-no-match = Nichts gefunden.
list-button = Objekte
list-loading = Lädt die Home-Assistant-Entitäten …
list-admin-only = Nur ein Admin-Gerät kann die Home-Assistant-Entitäten laden.
list-no-devices = Home Assistant hat seine Geräteliste nicht geschickt; wähle die Entitäten direkt.
panel-entity-missing = { $entity } ist in Home Assistant nicht verfügbar.

# settings window (P6.1.1)
settings-title = Einstellungen
settings-button = Einstellungen
settings-tab-device = Dieses Gerät
settings-tab-ha = Home Assistant
settings-tab-hub = Hub
settings-tab-devices = Geräte
settings-role = Rolle
settings-hub = Hub
settings-hub-status = Hub-Status
settings-hub-reachable = verbunden
settings-hub-unreachable = nicht erreichbar
settings-version = Version
settings-version-app = { $app }
settings-version-mismatch = diese App { $app }, Hub { $hub } – bring beide auf dieselbe Version
settings-language = Sprache
settings-language-system = System
settings-markers = Markierungen
settings-label-distance = Raumnamen ab
settings-default-view = Startansicht
settings-default-view-home = Startansicht des Hauses
settings-bottom-bars = Leisten unten
settings-media-bar = Medienleiste
settings-media-bar-hint = Der Player unten in der 3D-Ansicht, solange etwas läuft.
settings-media-pin = Fester Player
settings-media-pin-hint = Diesen Player immer zeigen, solange er spielt oder pausiert.
settings-media-pin-auto = Automatisch (zuletzt gestartet)
hub-settings-quick = Schnellzugriff
hub-settings-section-announce = Ansagen
hub-settings-tts = Stimme
hub-settings-tts-hint = Die TTS-Engine von Home Assistant, die Warnungen auf den Lautsprechern spricht.
hub-settings-tts-auto = Automatisch (erste Engine)
hub-settings-tts-language = Sprache
hub-settings-tts-language-hint = Die Sprache, die die Stimme spricht. Automatisch nimmt die Sprache des Geräts in der üblichen Variante der Stimme.
hub-settings-tts-language-auto = Automatisch (Gerätesprache)
hub-settings-tts-language-search = Sprachen suchen
hub-settings-tts-language-common = Häufig
hub-settings-tts-language-all = Alle Sprachen
hub-settings-tts-language-none = Keine Sprache passt.
hub-settings-tts-language-unknown = Home Assistant hat die Sprachen dieser Stimme nicht genannt.
hub-settings-quick-hint = Die Chips unten in der 3D-Ansicht auf jedem Gerät, das der Hub-Liste folgt (1–10: Schalter, Szenen, Skripte, Tasten, Auswahlen).
settings-quick = Schnellzugriff
settings-quick-hint = Die Chips unten in der 3D-Ansicht.
settings-quick-hub = Hub-Liste
settings-quick-hidden = Ausgeblendet
settings-quick-own = Eigene Liste
quick-add = Hinzufügen …
quick-remove = Entfernen
quick-full = Zehn Einträge: einen entfernen, um einen hinzuzufügen.
settings-osk = Bildschirmtastatur
settings-osk-auto = Automatisch
settings-osk-always = Immer
settings-osk-never = Nie
settings-startup = Start
settings-startup-role = Starten als
settings-startup-hub = Hub-Adresse
settings-kiosk = Kiosk
settings-kiosk-home = Zurück zur Startansicht nach
settings-kiosk-dim = Dimmen nach
settings-kiosk-dim-level = Gedimmte Helligkeit
settings-kiosk-night = Bildschirm nachts aus (von-bis)
settings-group-local = Lokal
settings-group-hub = Hub-weit · Admin
settings-tab-device-hint = Gilt nur für dieses Gerät. Andere Geräte am Hub behalten ihre eigenen Werte.
settings-tab-ha-hint = Die Verbindung des Hubs zu Home Assistant.
settings-tab-hub-hint = Gilt für alle Geräte am Hub.
settings-tab-defaults = Standards
settings-tab-defaults-hint = Was jedes Gerät nutzt, bis es einen eigenen Wert wählt. Unter Geräte können Admins einzelne Felder pro Gerät sperren.
settings-tab-devices-hint = Alle Geräte: Einstellungen, Sperren und Aktionen; neue Kopplungscodes.
settings-tab-backups-hint = Automatische Sicherungen des Hauses.
settings-tab-bundle-hint = Haus, Einstellungen und Themes als eine Datei.
settings-section-display = Darstellung
settings-section-input = Eingabe & Sicherheit
settings-language-hint = System folgt der Spracheinstellung des Geräts.
settings-quality-hint = Automatisch passt Schatten und Kantenglättung an die Bildrate an.
settings-markers-hint = Welche Geräte-Overlays über dem Modell schweben.
settings-label-distance-hint = Kameraabstand, ab dem Raumnamen eingeblendet werden.
settings-motion = Bewegung
settings-motion-hint = Wie stark die Oberfläche animiert; bei Qualität Niedrig immer reduziert.
settings-motion-subtle = Dezent
settings-motion-expressive = Ausdrucksstark
settings-motion-reduced = Reduziert
settings-default-view-hint = Wohin die Kamera beim Start und im Kiosk zurückkehrt.
settings-location-room = Standort-Raum
settings-location-room-none = Keiner
settings-location-room-hint = Der Raum, in dem dieser Bildschirm hängt: Die Kamera startet dort, der Kiosk kehrt dorthin zurück und seine Geräte stehen vorn in der Schnellzugriff-Leiste.
settings-ui-scale = UI-Größe
settings-ui-scale-hint = Macht Knöpfe und Text auf diesem Bildschirm größer oder kleiner; die 3D-Ansicht bleibt scharf.
settings-hidden-floors = Ausgeblendete Etagen
settings-hidden-rooms = Ausgeblendete Räume
settings-hidden-none = Keine
settings-hidden-hint = Auf diesem Bildschirm nicht sichtbar: nicht gezeichnet, nicht in Listen, Suche, Schnellzugriff oder Meldungen. Nur ein Anzeigefilter, kein Zugriffsschutz.
settings-section-announce = Ansagen
settings-announce = Hinweise ansagen
settings-announce-hint = Home Assistant spricht neue Hinweise auf einem Lautsprecher, auch wenn dieses Gerät aus ist.
settings-announce-speaker = Lautsprecher
settings-announce-speaker-hint = Automatisch: der Player im Raum dieses Geräts, sonst einer im Home-Assistant-Bereich mit dem Raumnamen.
settings-announce-speaker-auto = Automatisch (Raum)
settings-announce-min = Ansagen ab
settings-announce-min-hint = Der leichteste Hinweis, der gesprochen wird.
settings-announce-min-warning = Warnungen
settings-announce-min-critical = Nur kritische
settings-announce-quiet = Ruhezeit
settings-announce-quiet-hint = In diesem Zeitraum keine Ansagen.
settings-announce-quiet-night = Kiosk-Nacht
settings-announce-quiet-own = Eigener Zeitraum
settings-announce-test = Testansage
settings-announce-test-hint = Spielt einen kurzen Text auf dem Lautsprecher dieses Geräts.
settings-announce-test-button = Test abspielen
settings-announce-test-pending = Gesendet, warte auf Home Assistant …
settings-announce-test-played = Home Assistant hat sie abgespielt.
settings-announce-test-refused = Gerade nicht: ein Test pro 10 Sekunden.
settings-announce-test-no-speaker = Kein Lautsprecher für dieses Gerät gefunden, oder Home Assistant hat keine Stimme. Wähle oben einen Lautsprecher.
settings-announce-test-failed = Home Assistant hat sie nicht abgespielt
settings-alert-show = Meldungen
settings-alert-show-all = Alle
settings-alert-show-warning = Warnungen
settings-alert-show-none = Keine
settings-alert-show-hint = Welche Meldungen dieser Bildschirm zeigt: Glocke, ihre Liste, Titelzeile und die Warnfarbe der Callouts.
settings-osk-hint = Automatisch zeigt sie im Kiosk-Modus und bei Touch-Bedienung.
settings-device-name = Gerätename
settings-device-name-hint = Leer: der Rechnername.
settings-kiosk-night-hint = Von–bis, zum Beispiel 22:00-06:00; leer: nie.
settings-kiosk-orbit = Bildschirmschoner-Drehung nach
settings-kiosk-orbit-hint = Das Haus dreht sich nach dieser Ruhezeit langsam, bis jemand den Bildschirm berührt; beim Dimmen hört es auf.
settings-kiosk-orbit-off = Aus
settings-version-mismatch-hint = Bitte App und Hub auf dieselbe Version bringen.
settings-dirty = Ungespeicherte Änderungen
settings-discard = Verwerfen
settings-leave-title = Änderungen speichern?
settings-leave-body = Du hast auf „{ $page }“ ungespeicherte Änderungen. Sie gehen verloren, wenn du sie verwirfst.
settings-cancel = Abbrechen
field-default = Standard ({ $value })
field-locked = Von einem Admin gesperrt
field-use-default = Standard verwenden
settings-reset-defaults = Auf Standard zurücksetzen
settings-reset-title = Dieses Gerät zurücksetzen?
settings-reset-body = Jede Einstellung, die dieses Gerät geändert hat, folgt wieder dem Standard. Der Gerätename bleibt.
settings-reset-confirm = Zurücksetzen
hub-settings-alerts = Benachrichtigungen
hub-settings-alert-open = Tür oder Fenster offen ab
hub-settings-alert-unavailable = Nicht erreichbar ab
hub-settings-alert-battery = Batterie unter
settings-ha-connected = Verbunden
settings-ha-addon = Über das Home-Assistant-Add-on (Supervisor). Keine Anmeldung nötig.
settings-ha-connecting = Verbindet …
settings-ha-auth-failed = Anmeldung abgelehnt
settings-ha-offline = Nicht verbunden
settings-ha-info = { $n ->
    [one] HA { $version } · 1 Entität
   *[other] HA { $version } · { $n } Entitäten
}
settings-save = Speichern
settings-restart = Jetzt neu starten
settings-restart-needed = Die neue Startrolle gilt nach einem Neustart.
settings-import-theme = Theme importieren …
settings-theme-imported = Theme importiert.
settings-err-dim-before-home = Das Dimmen muss nach der Rückkehr zur Startansicht kommen.
settings-err-dim-level = Die gedimmte Helligkeit muss zwischen 5 und 100 % liegen.
settings-err-hub-address = Gib den Hub als Host oder Host:Port an.
settings-err-night = Gib die Nacht als von-bis an, zum Beispiel 22:00-06:00.
settings-err-language = Unbekannte Sprache.
settings-err-orbit = Die Bildschirmschoner-Drehung beginnt nach 10 bis 3600 Sekunden.
settings-err-store = Die Einstellungen konnten nicht gespeichert werden.
profile-conflict = Ein Admin hat die Einstellungen geändert; dieses Gerät zeigt die neuen.
role-standalone = Eigenständig
role-hub = Hub (ohne Fenster)
role-hub-app = Hub mit App
role-client = Client eines Hubs
role-web = Browser
settings-dashboards = Dashboards und Schwellwerte …

# bundles (P6.1.2)
settings-tab-bundle = Sicherungsdatei
bundle-export = Alles in eine .floorlight-Datei exportieren
bundle-export-row = Sicherungsdatei
bundle-export-row-hint = Häuser, Einstellungen und Themes in einer .floorlight-Datei.
bundle-import-row = Aus Datei wiederherstellen
bundle-import-row-hint = Zeigt vorher, was sich ändert.
bundle-include-credentials = Zugangsdaten einschließen (HA-Token, Hub-Kopplung)
bundle-secrets-warning = Wer diese Datei hat, kann dein Zuhause steuern. Bewahre sie sicher auf.
bundle-secrets-insecure = Zugangsdaten brauchen eine sichere Verbindung (HTTPS oder dieses Gerät) und werden hier weggelassen.
bundle-export-button = Exportieren …
bundle-import = Eine .floorlight-Datei importieren
bundle-import-button = Datei wählen …
bundle-from-version = Geschrieben von floorlight { $version }
bundle-houses-new = Neue Häuser:
bundle-themes-new = Neue Themes:
bundle-themes-kept = Behaltene Themes (existieren schon):
bundle-config-changes = Geänderte Einstellungen:
bundle-apply = Übernehmen

# backups (P6.1.3)
settings-tab-backups = Sicherungen
backups-hint = Vor jedem Speichern wird das Haus gesichert (die letzten 20, eine pro Tag für 14 Tage, höchstens 50 MB).
backups-none = Noch keine Sicherungen.
backups-kind-rolling = vor dem Speichern
backups-kind-daily = täglich
backups-kind-migration = vor einem Update
backups-restore = Wiederherstellen
backups-restore-confirm = Wirklich wiederherstellen (das aktuelle Haus wird gesichert)

# HA login (P6.2.1)
ha-login-title = Bei Home Assistant anmelden
ha-login-user = Benutzername
ha-login-password = Passwort
ha-login-sign-in = Anmelden
ha-login-mfa = Gib den Code aus { $module } ein.
ha-login-confirm = Bestätigen
ha-login-done = Angemeldet. floorlight erneuert den Zugang selbst.
ha-login-or-token = Oder speichere unten einen langlebigen Zugangstoken.
ha-login-failed-invalid-auth = Benutzername oder Passwort falsch.
ha-login-failed-invalid-code = Falscher Code.
ha-login-failed-aborted = Home Assistant hat die Anmeldung abgebrochen. Versuch es noch einmal.
ha-login-failed-network = Home Assistant ist unter dieser Adresse nicht erreichbar.
ha-login-failed-http = Home Assistant hat mit einem Fehler geantwortet.
ha-login-failed-unexpected = Home Assistant hat unerwartet geantwortet.
ha-login-failed-busy = Eine Anmeldung läuft schon.
ha-login-failed-insecure-transport = Die Anmeldung braucht eine sichere Verbindung (HTTPS oder dieses Gerät).
ha-login-failed-invalid-url = Die Adresse muss mit ws:// oder wss:// beginnen.
ha-login-failed-write-failed = Die Anmeldung konnte nicht gespeichert werden.
ha-login-failed-expired = Von Home Assistant abgemeldet. Melde dich neu an.
ha-login-failed-no-login = Keine Anmeldung wartet auf einen Code.
settings-keyring = Geheimnisse
settings-keyring-hint = Home-Assistant-Token im Schlüsselbund des Systems ablegen
# on-screen keyboard (P6.3.1)
osk-shift = Umschalt
osk-backspace = Rücktaste
osk-enter = Eingabe
osk-space = Leerzeichen
osk-close = Tastatur schließen

# messages without a key of their own (P6.4.1)
error-detail = Etwas ist schiefgegangen: { $detail }
touch-pin-unsupported = Dieses Gerät hat keinen Touch-Editor.
demo-cannot-save = Die Demo kann nicht speichern. Verbinde dich mit einem Hub.
dash-threshold-warn = Warnung ab { $v }
dash-threshold-crit = kritisch ab { $v }
list-devices = Geräte
list-device-unplaced = Noch nicht im Haus platziert: platziere es im Editor (E).
devices-qr = Oder mit dem Handy scannen:
devices-this = Dieses Gerät
devices-online = Online
devices-never-seen = Nie gesehen
devices-first-user = zuerst genutzt von { $user }
devices-open = Öffnen
devices-remove = Entfernen
devices-remove-confirm = Wirklich entfernen
devices-actions = Aktionen
devices-identify = Identifizieren
devices-reload = Neu laden
devices-copy-from = Kopieren von …
devices-rename = Name
devices-rename-do = Umbenennen
devices-reset-confirm = Wirklich zurücksetzen
devices-remove-device = Gerät entfernen
devices-identify-label = Bildschirm finden
devices-identify-hint = Zeigt den Gerätenamen 5 s lang auf seinem Bildschirm.
devices-reload-label = Bildschirm neu laden
devices-reload-hint = Das Gerät holt Haus und Einstellungen neu.
devices-copy-from-label = Einstellungen übernehmen von
devices-copy-from-hint = Übernimmt die eigenen Werte eines anderen Geräts. Name, Raum und Sperren bleiben.
devices-rename-hint = Steht in dieser Liste und oben auf der Geräteseite.
devices-danger = Zurücksetzen und entfernen
devices-reset-hint = Verwirft die eigenen Werte des Geräts. Es folgt dann den Standards.
devices-reset = Zurücksetzen
devices-remove-hint = Der Hub vergisst das Gerät und seine Einstellungen.
field-lock = Sperren
field-lock-on = Gesperrt
identify-title = Dieser Bildschirm ist

## Server messages (phase 6 review I5)
bundle-note-backup = Die bisherige { $file } wurde als Sicherung behalten.
bundle-note-house = Haus importiert als { $file }.
bundle-note-theme = Theme { $file } importiert.
bundle-note-theme-kept = Theme { $file } existiert schon und wurde behalten.
bundle-note-hub = Hub-Einstellungen importiert.
bundle-note-settings = Einstellungen importiert.
bundle-note-credentials = Zugangsdaten importiert.
bundle-note-credentials-skipped = Zugangsdaten übersprungen („Zugangsdaten einschließen“ ankreuzen, um sie zu importieren).
bundle-note-credentials-insecure = Zugangsdaten weggelassen: Diese Verbindung ist nicht sicher.
bundle-note-ignored = { $file } ignoriert.
bundle-note-restart = Starte floorlight neu, um die importierten Einstellungen zu nutzen.
bundle-note-reloaded = Die importierten Hub-Einstellungen und Zugangsdaten sind aktiv.
bundle-error-not-bundle = Das ist kein .floorlight-Paket.
bundle-error-no-manifest = Dem Paket fehlt das Manifest.
bundle-error-newer-format = Das Paket hat Format { $format }; diese Version liest Format { $supported }. Bitte floorlight aktualisieren.
bundle-error-unsafe-path = Das Paket enthält einen unsicheren Pfad ({ $file }) und wurde abgelehnt.
bundle-error-too-large = { $file } im Paket ist zu groß.
bundle-error-invalid = Das Paket ist beschädigt.
bundle-error-invalid-file = { $file } im Paket ist ungültig; nichts wurde importiert.
bundle-error-write = Die Dateien konnten nicht geschrieben werden (siehe Log des Hubs).
bundle-error-export = Der Export ist fehlgeschlagen (siehe Log des Hubs).
bundle-error-no-config = Dieser Hub hat keinen Konfigurationsordner.
bundle-error-upload-too-large = Die Datei ist größer als { $mib } MiB und kann nicht gesendet werden.
theme-error-too-large = Die Theme-Datei ist größer als { $kib } KiB.
theme-error-invalid = Die Theme-Datei ist ungültig: { $detail }
theme-error-builtin = „{ $name }“ ist der Name eines eingebauten Themes.
theme-error-write = Das Theme konnte nicht gespeichert werden (siehe Log des Hubs).
theme-error-no-config = Dieser Hub hat keinen Konfigurationsordner.
backup-restore-failed = Diese Sicherung konnte nicht wiederhergestellt werden (siehe Log des Hubs).
house-unknown = Im Häuser-Ordner gibt es kein Haus „{ $name }“.
house-switch-failed = Das Haus „{ $name }“ konnte nicht geöffnet werden (siehe Log des Hubs).
error-unknown = Etwas ist schiefgelaufen.

## Phase 7 device kinds
cover-open = Öffnen
cover-close = Schließen
cover-stop = Stopp
cover-position = Position
tap-confirm = { $name }: { $action }?
fan-speed = Geschwindigkeit
fan-preset = Voreinstellung
climate-current = Aktuell { $value }
climate-target = Solltemperatur
climate-mode = Modus
climate-mode-off = Aus
climate-mode-heat = Heizen
climate-mode-cool = Kühlen
climate-mode-heat-cool = Heizen und Kühlen
climate-mode-auto = Automatisch
climate-mode-dry = Entfeuchten
climate-mode-fan-only = Nur Lüfter
lock-lock = Abschließen
lock-unlock = Aufschließen
trigger-run = Ausführen
triggers-title = Auslöser
triggers-add = Hinzufügen
triggers-hint = Szenen, Skripte und Taster für die Leiste oben.
presence-targets = Radar-Ziele: { $count }
presence-fill = Ziele eintragen
presence-fill-hint = ESPHome LD2450: der Entitätsname vor _target_1_x, z. B. sensor.flur_radar
editor-occupancy = Belegung
list-assign-hint = Klicke ein Gerät an, um es { $object } zuzuweisen.
elevation-open = Wandansicht
elevation-title = Wandansicht
elevation-hint = Tür oder Fenster ziehen zum Verschieben, die rechte Kante für die Breite, die obere Kante für die Höhe.
tap-confirm-run = Ausführen

## Phase 8 navigation and shell
nav-3d = 3D-Ansicht
nav-dashboard = Dashboard
nav-list = Liste
nav-editor = Editor
nav-theme = Theme
nav-settings = Einstellungen
nav-search-hint = Geräte, Räume und Entitäten suchen
nav-ha-label = Home Assistant
nav-conn-connected = Mit Home Assistant verbunden
nav-theme-dark = Dunkel
nav-theme-light = Hell
nav-theme-all = Einstellungen → Hub
nav-role-admin = Admin
nav-role-controller = Steuerung
nav-role-viewer = Ansicht
nav-version-mismatch = Hub { $hub } / { $client }
editor-leave-title = Ungespeicherte Änderungen
editor-leave-body = Änderungen vor dem Verlassen des Editors speichern?
editor-leave-save = Speichern und verlassen
editor-leave-discard = Verwerfen

## Phase 8 3D view chrome
chrome-floor-head = Etage
chrome-walls-head = Wände
chrome-walls-auto = Auto
chrome-all-floors = Alle Etagen
chrome-rooms-count = { $count ->
    [1] 1 Raum
   *[other] { $count } Räume
}
chrome-outdoor-count = { $count ->
    [1] 1 Außenbereich
   *[other] { $count } Außenbereiche
}
chrome-live = Live
chrome-offline = Offline
chrome-lamps-on = { $on } von { $total } Lampen an
chrome-tool-zoom-in = Hineinzoomen
chrome-tool-zoom-out = Herauszoomen
chrome-tool-north = Norden
chrome-tool-home = Startansicht
chrome-tool-walls = Wände
chrome-tool-layers = Ebenen
chrome-sun-status = Sonne · Azimut { $az }° · Höhe { $alt }°
chrome-hint = Tippen schaltet · lange drücken öffnet Details
editor-more = Mehr
theme-locked = Theme auf diesem Gerät von einem Admin gesperrt

## Raumsteuerung (1.3)
room-sheet-sub = Raum
room-power-now = Gerade { $power }
room-all-off = Alles aus
room-all-on = Alles an
room-brightness = Helligkeit
room-covers-open = Rollos öffnen
room-covers-close = Rollos schließen
room-scenes = Szenen
room-group-lights = Licht
room-group-covers = Rollos
room-group-climate = Klima
room-group-media = Medien
room-group-switches = Schalter
room-group-sensors = Sensoren

## Direkte Bedienung (1.3)
adjust-brightness = Helligkeit
adjust-position = Position

## Kameras (1.3)
camera-loading = Bild wird geladen …
camera-unavailable = Kein Bild von dieser Kamera.
camera-refresh-hint = Alle 10 Sekunden ein neues Bild, solange dieses Fenster offen ist.

## Energie (1.3)
energy-title = Energie
energy-home = Haus
energy-solar = Solar
energy-grid = Netz
energy-battery = Akku
energy-import = Bezug
energy-export = Einspeisung
energy-charging = lädt
energy-discharging = entlädt
energy-self-supply = { $pct } % aus Solar und Akku

## Haushaltsgeräte (1.3)
appliance-running = Läuft
appliance-idle = Läuft nicht

## Saugroboter (1.3)
vacuum-cleaning = Saugt
vacuum-returning = Fährt zurück
vacuum-docked = In der Station
vacuum-paused = Pausiert
vacuum-idle = Bereit
vacuum-error = Fehler
vacuum-unknown = Unbekannt
vacuum-start = Starten
vacuum-pause = Pause
vacuum-dock = Zur Station
vacuum-clean-room = Diesen Raum saugen

## Grundriss-Vorlage (1.3)
underlay-title = Grundriss unter „{ $name }“
underlay-hint = Eine Zeichnung oder ein Foto des Grundrisses (PNG oder JPEG) importieren und nachzeichnen.
underlay-import = Grundriss importieren …
underlay-opacity = Deckkraft
underlay-rotation = Drehung
underlay-lock = Gesperrt
underlay-calibrate = Kalibrieren
underlay-remove = Entfernen
underlay-calibrate-first = Den ersten von zwei Punkten mit bekanntem Abstand anklicken.
underlay-calibrate-second = Den zweiten Punkt anklicken.
underlay-calibrate-distance = Den echten Abstand der beiden Punkte eingeben.
underlay-distance = Abstand
underlay-apply = Maßstab übernehmen
underlay-error-too-large = Das Bild ist größer als 8 MiB.
underlay-error-not-image = Diese Datei ist kein PNG- oder JPEG-Bild.
underlay-error-demo = Die Demo kann keine Bilder speichern.
underlay-error-failed = Der Hub konnte das Bild nicht speichern.

## Plan check (ADR 0063)
check-title = Planprüfung
check-ok = Keine Probleme im Grundriss.
check-crossing = Zwei Wände kreuzen sich.
check-node-on-wall = Ein Punkt liegt auf einer Wand, ohne sie zu teilen.
check-overlap = Zwei Räume oder Außenbereiche überlappen sich.
check-merge = Zwei Wände laufen gerade weiter und könnten eine Wand sein.
check-zero = Eine Wand ist kürzer als 1 cm.
check-duplicate = Zwei Wände verbinden dieselben Punkte.
check-unknown-node = Eine Wand oder ein Raum nennt einen Punkt, den es nicht gibt.
check-show = Zeigen
check-coincident = Zwei Punkte liegen übereinander, sind aber nicht verbunden.
check-overlap-walls = Zwei Wände liegen übereinander.
