# Preview deployment (phase 8)

A 👁 preview to-do runs these steps, then asks the owner in the chat and waits. They target the owner's Mac and ZimaBoard; the paths and hosts are the owner's setup (see the session memory). Nothing here needs sudo.

**Rule:** the Mac app and the ZimaBoard hub always run the **same commit** (the protocol gains appended fields during phase 8).

## 1. Build on the Mac

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo xtask web-build                       # browser client into dist/ (embedded by the hub)
cargo build --release -p floorlight-app     # target/release/floorlight (the Mac app needs no web feature)
```

## 2. Deploy to the ZimaBoard (hub + web client, the real house)

```sh
rsync -a --delete --exclude target --exclude .git --exclude '*.zip' ./ server212:floorlight-src/
ssh server212 'cd ~/floorlight-src && ~/.cargo/bin/cargo build --release -p floorlight-app --features web'
```

The first build takes about 20 minutes. Later builds are incremental because `~/floorlight-src/target` stays. Run the build in the background, and use the wait to prepare the screenshots.

The hub build needs `--features web`, or the hub answers the browser with "this hub was built without the web client". The `[f]` in the patterns below keeps `pkill` from matching (and killing) the ssh command's own shell.

Then replace the hub binary and restart it. Stop the hub **first**: a running binary cannot be overwritten ("Text file busy"), and a second hub refuses to start while the first holds `hub/lock`.

Run these as **separate** ssh calls: if one command line contains both `pkill -f "[f]loorlight --role hub"` and the later `floorlight --role hub` start, the pattern matches the ssh shell itself, and `pkill` kills it before the copy and the start (happened at preview 2).

```sh
ssh server212 'cp ~/.local/bin/floorlight ~/.local/bin/floorlight.before-preview'
ssh server212 'pkill -f "[f]loorlight --role hub"; while pgrep -f "[f]loorlight --role hub" >/dev/null; do sleep 0.5; done'
ssh server212 'cp ~/floorlight-src/target/release/floorlight ~/.local/bin/floorlight'
ssh server212 '(setsid nohup ~/.local/bin/floorlight --role hub > ~/fl-hub.log 2>&1 < /dev/null & disown)'
ssh server212 'sleep 3; pgrep -fa "[f]loorlight --role"; tail -5 ~/fl-hub.log'    # expect "hub listening" and no error
```

Rollback: copy `floorlight.before-preview` back, then restart the same way.

## 3. Start on the Mac

Quit any running `floorlight` first (`pkill -f target/release/floorlight`).

| What | Command | Compare with |
|---|---|---|
| Demo (side-by-side with the references) | `target/release/floorlight --demo --quality high --size 1440x900` | `docs/design/ref/*.png` |
| Demo, opaque glass | the same with `--quality medium` | — |
| Real house via the hub | `target/release/floorlight --role client --connect 192.168.1.212:7420 --quality high` (remote: `100.81.253.35:7420` over Tailscale) | — |
| Kiosk size | add `--size 800x480 --kiosk` | — |
| Component gallery | `target/release/floorlight --gallery` | — |

Start each one in the background with its log in `/tmp/fl-preview-<name>.log`.

`--quality` only applies to `--bench`; a window takes the device setting. For a fixed level, write it into the device config of a fresh cache dir before the start, e.g. `printf '[device]\nname = "Preview Mac"\n\n[viewer]\nquality = "ultra"\n' > <cache>/floorlight/demo/config/floorlight/config.toml` (found at preview 5b). The `name` keeps the computer's name out of the screenshots.

**Screenshots:** take window captures only (`screencapture -x -o -l <window-id> out.png`). Never capture the full screen, because other windows show private data. On macOS, query the window id via `CGWindowListCopyWindowInfo` (Swift) filtering `kCGWindowName` containing `"floorlight"` — `winit` creates a hidden unnamed helper window, so matching by owner name or size alone can grab the wrong window.

## 4. Web client

| What | How |
|---|---|
| Real house | the iPhone opens `https://192.168.1.212:7420` (it is already paired) |
| Demo on the phone | run the demo as a hub on the Mac: `target/release/floorlight --role hub+app --demo --port 7421`, and pair the phone with a code from that window (Settings → Devices). The Mac's address changes (`ipconfig getifaddr en0`) |
| Gallery | add `?gallery=1` |

## 5. Ask

Write a short German message to the owner:
1. what changed since the last preview
2. what runs where (Mac demo, Mac real, ZimaBoard, phone URL)
3. the quality level
4. the screenshots
5. 2–4 concrete questions as AskUserQuestion, each with ratings (recommendation 1–10, effort 1–10) and the recommended option first

Record the answers in `docs/design/README.md` §10 and fix the feedback before the next to-do.
