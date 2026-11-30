# Preview deployment (phase 8)

A 👁 preview to-do runs these steps, then asks the owner in the chat and waits. They target the owner's Mac and ZimaBoard; the paths and hosts are the owner's setup (see the session memory). Nothing here needs sudo.

**Rule:** the Mac app and the ZimaBoard hub always run the **same commit** (the protocol gains appended fields during phase 8).

## 1. Build on the Mac

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo xtask web-build                       # browser client into dist/ (embedded by the hub)
cargo build --release -p floorlight-app     # target/release/floorlight
```

## 2. Deploy to the ZimaBoard (hub + web client, the real house)

```sh
rsync -a --delete --exclude target --exclude .git --exclude '*.zip' ./ server212:floorlight-src/
ssh server212 'cd ~/floorlight-src && ~/.cargo/bin/cargo build --release -p floorlight-app'
```

The first build takes about 20 minutes. Later builds are incremental because `~/floorlight-src/target` stays. Run the build in the background, and use the wait to prepare the screenshots.

Then replace the hub binary and restart it:

```sh
ssh server212 'cp ~/.local/bin/floorlight ~/.local/bin/floorlight.before-preview \
  && cp ~/floorlight-src/target/release/floorlight ~/.local/bin/floorlight \
  && pkill -f "floorlight --role hub"; sleep 1; \
  setsid nohup ~/.local/bin/floorlight --role hub > ~/fl-hub.log 2>&1 < /dev/null & disown'
ssh server212 'sleep 3; tail -5 ~/fl-hub.log'    # expect "listening" and no error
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

**Screenshots:** take window captures only (`screencapture -x -o -l <window-id> out.png`; the window id comes from `osascript` / System Events). Never capture the full screen, because other windows show private data.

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
