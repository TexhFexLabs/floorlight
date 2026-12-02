# floorlight for Home Assistant

A Home Assistant add-on repository with one add-on: **floorlight**, a native 3D dashboard
of your home. The add-on runs the floorlight hub inside Home Assistant, connects to Home
Assistant on its own and adds a **floorlight** entry to the sidebar.

## Install

[![Open your Home Assistant instance and show the floorlight add-on.](https://my.home-assistant.io/badges/supervisor_addon.svg)](https://my.home-assistant.io/redirect/supervisor_addon/?addon=4ddba393_floorlight&repository_url=https%3A%2F%2Fgithub.com%2FTexhFexLabs%2Ffloorlight-ha)

The button adds this repository to your Home Assistant and opens the add-on. Then:
**Install** → **Start** → open **floorlight** in the sidebar (the add-on turns on **Show in sidebar** itself at its first start).

Or by hand: **Settings → Add-ons → Add-on store → ⋮ → Repositories**, add
`https://github.com/TexhFexLabs/floorlight-ha`, then open **floorlight** in the store.

[![Add this repository to your Home Assistant.](https://my.home-assistant.io/badges/supervisor_add_addon_repository.svg)](https://my.home-assistant.io/redirect/supervisor_add_addon_repository/?repository_url=https%3A%2F%2Fgithub.com%2FTexhFexLabs%2Ffloorlight-ha)

Needs Home Assistant OS or a Supervised installation (amd64 or aarch64).

## What you get

- the floorlight dashboard in the sidebar, signed in with your Home Assistant user:
  Home Assistant administrators are floorlight admins, every other user can see and switch
- no URL and no token to enter: the add-on talks to Home Assistant directly
- the Mac, Linux and wall-display apps pair with a code from the panel and connect to
  `<your HA host>:7420`

See the add-on's [documentation](floorlight/DOCS.md).

The images are built by the release workflow of
[TexhFexLabs/floorlight](https://github.com/TexhFexLabs/floorlight); this repository only
holds the add-on's description.

## License

MIT or Apache-2.0, at your option.
