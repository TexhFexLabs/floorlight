# ZimaBoard self-hosted runner

The ZimaBoard (Intel N-series, real Intel GPU) is the venue for **absolute** performance budgets (SPEC §7, `budgets.toml` `[venue.zimaboard]`). It runs `.github/workflows/bench.yml` on pushes to `main`, on pull requests from branches inside this repository and on manual dispatch. It **never** runs pull requests from forks (SPEC §12): the job's `if:` guard compares the head repository with this one.

Benchmarks render **offscreen** (`floorlight --bench`, see `crates/app/src/bench.rs`), so the runner needs a GPU render node but no display.

## 1. System packages (as an admin user)

Debian 12 / Ubuntu 24.04:

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config git curl ca-certificates \
  mesa-vulkan-drivers libvulkan1 vulkan-tools intel-media-va-driver
```

Check the GPU: `vulkaninfo --summary` must list an Intel device (`Intel(R) ... Graphics`, driver ANV), not only `llvmpipe`.

## 2. A dedicated runner user (no sudo)

```sh
sudo adduser --disabled-password --gecos "" gh-runner
# GPU render node access without root
sudo usermod -aG render,video gh-runner
```

As `gh-runner` (`sudo -iu gh-runner`), install Rust; the repo's `rust-toolchain.toml` selects the version:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
```

## 3. Register the runner

1. GitHub → repository **Settings → Actions → Runners → New self-hosted runner** → Linux x64. Copy the download commands and the registration token (valid for one hour; do not paste it anywhere else).
2. As `gh-runner`, in `~/actions-runner`, run the download commands, then:

   ```sh
   ./config.sh --url https://github.com/TexhFexLabs/floorlight \
     --token <REGISTRATION_TOKEN> \
     --name zimaboard --labels self-hosted,linux,x64,gpu-intel \
     --work _work --unattended
   ```

3. Install it as a service (as the admin user, from `~gh-runner/actions-runner`):

   ```sh
   sudo ./svc.sh install gh-runner
   sudo ./svc.sh start
   sudo ./svc.sh status
   ```

4. Repository **Settings → Actions → General → Fork pull request workflows**: keep "Require approval for all external contributors" on. The workflow guard is the second line of defence once the repo is public.

## 4. First run

GitHub → **Actions → Bench (ZimaBoard) → Run workflow** on `main`. Expected:
- the job is picked up by `zimaboard`;
- `adapter` in the bench output says Vulkan and an Intel GPU (not `llvmpipe`);
- the four scenarios run and `budget-check --venue zimaboard` prints its table. Budgets may fail until the vertical slice (P1.7.1) lands: `toggle` has no tap latency before it.

Reports are uploaded as the `bench-zimaboard` artifact.

## Alternative: windowed benchmarks with cage

Offscreen is the default and measures CPU + GPU work without vsync. To measure through a real swapchain later (present timing, compositor), run the app under `cage` on a dummy HDMI plug:

```sh
sudo apt-get install -y cage
# as gh-runner, from a systemd user unit or the job itself:
WLR_BACKENDS=drm cage -- target/release/floorlight --house examples/houses/bench.ron
```

This needs a seat for `gh-runner` (`loginctl enable-linger gh-runner`, membership in `video`/`input`) and is not wired into `bench.yml` yet.

## Maintenance

- The runner updates itself. `sudo ./svc.sh status` shows its state; logs are in `~gh-runner/actions-runner/_diag/`.
- `~gh-runner/actions-runner/_work` holds a cargo target dir per workflow; clear it if the disk fills (`rm -rf _work/floorlight/floorlight/target`).
- Remove the runner: `./config.sh remove --token <REMOVAL_TOKEN>` (token from the same settings page).
