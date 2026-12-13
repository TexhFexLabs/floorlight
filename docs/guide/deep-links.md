# Deep links: open floorlight at a room or device

A deep link opens floorlight at a room, a device, a saved view or a page. The same parameters work in the iPhone app and in the web client.

| Parameter | Value | Example |
|---|---|---|
| `room` | a room id, or a room name (case does not matter) | `room=bath` |
| `show` | an entity of the house (opens its detail panel) | `show=binary_sensor.bath_window` |
| `view` | the name of a saved view | `view=Upstairs` |
| `page` | `3d`, `dashboard`, `list` or `settings` | `page=dashboard` |

Every parameter is optional. A link with a room, device or view and no page opens the 3D view. Names that the house does not know are ignored with a notice. A link only navigates; it never switches a device.

Encode spaces and special characters (`view=Ground%20floor` or `view=Ground+floor`). Entities of another source keep their prefix: `show=2%3Asensor.co2` for `2:sensor.co2`.

## iPhone app

```
floorlight://open?room=bath&show=binary_sensor.bath_window
```

## Web client

Add the same parameters to the hub's address (or the add-on panel's address):

```
https://hub.example.org:7420/?room=bath&page=3d
```

## From a Home Assistant notification

With the Home Assistant Companion app, a notification action can open a URI. In an automation:

```yaml
action: notify.mobile_app_my_iphone
data:
  message: "The bath window is open"
  data:
    actions:
      - action: URI
        title: Show in floorlight
        uri: "floorlight://open?room=bath&show=binary_sensor.bath_window"
```

Tapping the notification itself can open the link too (`url:` on iOS, `clickAction:` on Android):

```yaml
  data:
    url: "floorlight://open?room=bath"
```

On a phone without the floorlight app, use the web form (`https://…/?room=bath`) instead.
