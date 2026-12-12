# The iOS app's own screens (ADR 0071). Kept apart from main.ftl.

ios-setup-title = Connect to floorlight
ios-setup-intro = floorlight shows your home from a floorlight hub. Scan the pairing code the hub shows in Settings → Devices, or enter its address.
ios-setup-address = Hub address
ios-setup-address-hint = 192.168.1.10 or hub.local:7420
ios-setup-continue = Continue
ios-setup-scan = Scan pairing code
ios-setup-demo = Try the demo
ios-setup-connecting = Connecting to the hub …
ios-setup-bad-address = Enter a host name or an IP address, optionally with :port.
ios-setup-fp-mismatch = The hub's certificate does not match the scanned pairing code. Do not pair; check the hub.
ios-setup-bad-qr = This is not a floorlight pairing code.
ios-setup-verified = Certificate checked against the scanned code.
ios-setup-back = Back
ios-setup-ha-open = Connect through Home Assistant
ios-setup-ha = Sign in to Home Assistant
ios-setup-ha-intro = Away from home, floorlight reaches the hub through Home Assistant's floorlight add-on. Your password goes to Home Assistant only; floorlight keeps a revocable login in the Keychain.
ios-setup-ha-url = Home Assistant address
ios-setup-ha-url-hint = https://homeassistant.example.org
ios-setup-ha-user = User name
ios-setup-ha-password = Password
ios-setup-ha-mfa = Code from your authenticator app
ios-setup-ha-sign-in = Sign in
ios-setup-ha-bad-url = Enter the address as https://host or https://host:port.
ios-setup-ha-needs-https = Away from home floorlight signs in over the internet, so Home Assistant's address must start with https:// (for example your Nabu Casa address). At home, pair with the hub directly instead.
