//! `cargo xtask bench --scenario <s> --venue <v> [--house <ron>] [--size WxH] [--bin <path>]
//! [--repeat <n>]`
//!
//! Starts the mock Home Assistant in-process with an entity for every binding in the house
//! plus noise traffic on unbound sensors, runs the release `floorlight` binary with
//! `--bench`, stamps the venue into its report and writes it to
//! `target/bench/<venue>/<scenario>.json`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use floorlight_core::BenchReport;
use floorlight_testkit::{MockEntity, MockHa, NoiseTraffic, Scenario};

/// Noise on entities nothing is bound to: 20 changes per second over 100 sensors.
pub const NOISE: (u32, u32) = (20, 100);
/// `idle-live`: 50 changes/s on 200 unbound sensors (P4.1.2).
pub const NOISE_LIVE: (u32, u32) = (50, 200);

pub struct BenchArgs {
    pub scenario: String,
    pub venue: String,
    pub house: PathBuf,
    pub size: String,
    pub bin: Option<PathBuf>,
    /// Runs; the run with the median frame p95 is reported (noisy shared runners).
    pub repeat: u32,
    /// `toggle` through a hub over TLS (P3.2.1); the report is `toggle-remote`.
    pub remote: bool,
    /// With `--remote`: the paired hub to measure against, instead of one in-process.
    pub connect: Option<String>,
    /// `--quality low|mobile|medium|high|ultra|auto` for the app (P5.3.2, ADR 0065); the report gets a suffix.
    pub quality: Option<String>,
}

impl BenchArgs {
    /// The report's scenario name (and file stem).
    pub fn report_name(&self) -> String {
        let base = if self.remote {
            format!("{}-remote", self.scenario)
        } else {
            self.scenario.clone()
        };
        match &self.quality {
            Some(q) => format!("{base}-{q}"),
            None => base,
        }
    }
}

pub fn parse(root: &Path, mut it: impl Iterator<Item = String>) -> Result<BenchArgs, String> {
    let mut a = BenchArgs {
        scenario: String::new(),
        venue: String::new(),
        house: root.join("examples/houses/bench.ron"),
        size: "1920x1080".into(),
        bin: None,
        repeat: 1,
        remote: false,
        connect: None,
        quality: None,
    };
    while let Some(flag) = it.next() {
        let mut v = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--scenario" => a.scenario = v()?,
            "--venue" => a.venue = v()?,
            "--house" => a.house = PathBuf::from(v()?),
            "--size" => a.size = v()?,
            "--bin" => a.bin = Some(PathBuf::from(v()?)),
            "--repeat" => {
                a.repeat = v()?
                    .parse()
                    .ok()
                    .filter(|n: &u32| *n >= 1)
                    .ok_or("--repeat needs a number ≥ 1")?;
            }
            "--remote" => a.remote = true,
            "--connect" => a.connect = Some(v()?),
            "--quality" => {
                let q = v()?;
                if !["low", "mobile", "medium", "high", "ultra", "auto"].contains(&q.as_str()) {
                    return Err("--quality must be low, mobile, medium, high, ultra or auto".into());
                }
                a.quality = Some(q);
            }
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    if a.remote && a.scenario != "toggle" {
        return Err("--remote works with --scenario toggle only".into());
    }
    if a.connect.is_some() && !a.remote {
        return Err("--connect needs --remote".into());
    }
    if !SCENARIOS.contains(&a.scenario.as_str()) {
        return Err(
            "--scenario must be idle, idle-live, orbit, orbit-lit, orbit-ultra, toggle, startup or ui-anim"
                .into(),
        );
    }
    if a.venue.is_empty() {
        return Err("--venue is required (lavapipe, mac, zimaboard, pi4, pi5)".into());
    }
    Ok(a)
}

/// The scenarios `--scenario` accepts.
pub const SCENARIOS: [&str; 8] = [
    "idle",
    "idle-live",
    "orbit",
    "orbit-lit",
    "orbit-ultra",
    "toggle",
    "startup",
    "ui-anim",
];

/// [`mock_entities`] for `scenario`: `orbit-lit` turns every light on at full brightness
/// (warm white), so every lamp glows (P5.1.1).
pub fn mock_entities_for(house: &floorlight_house::House, scenario: &str) -> Vec<MockEntity> {
    let mut e = mock_entities(house);
    if scenario == "orbit-lit" {
        for m in e.iter_mut().filter(|m| m.entity_id.starts_with("light.")) {
            *m = MockEntity::new(&m.entity_id, "on").with_attr("brightness", 255.into());
        }
    }
    e
}

/// Mock entities for every entity the house binds, in a plausible initial state.
pub fn mock_entities(house: &floorlight_house::House) -> Vec<MockEntity> {
    let mut ids: Vec<String> = house
        .floors
        .iter()
        .flat_map(|f| f.objects.iter())
        .filter_map(|o| o.entity.as_ref().map(|e| e.0.to_string()))
        .collect();
    ids.sort();
    ids.dedup();
    ids.iter()
        .map(|id| {
            let state = match id.split('.').next() {
                Some("sensor") => "21.0",
                _ => "off",
            };
            MockEntity::new(id, state)
        })
        .collect()
}

/// The entity the mock flips during `toggle` to measure HA change → present: the last
/// bound light or switch that is not the tapped lamp's.
pub fn flip_target(house: &floorlight_house::House) -> Option<String> {
    let tapped = house.floors.iter().find_map(|f| {
        f.objects
            .iter()
            .find(|o| matches!(o.kind, floorlight_house::ObjectKind::Lamp(_)))
            .and_then(|o| o.entity.as_ref().map(|e| e.0.to_string()))
    });
    mock_entities(house)
        .into_iter()
        .map(|m| m.entity_id)
        .rfind(|id| {
            (id.starts_with("light.") || id.starts_with("switch.")) && Some(id) != tapped.as_ref()
        })
}

pub fn bench_dir(root: &Path, venue: &str) -> PathBuf {
    root.join("target/bench").join(venue)
}

/// The report of the run with the median frame p95 (the upper median for an even count).
pub fn median_report(mut runs: Vec<BenchReport>) -> Option<BenchReport> {
    if runs.is_empty() {
        return None;
    }
    runs.sort_by(|a, b| a.frame_p95_ms.total_cmp(&b.frame_p95_ms));
    let mid = runs.len() / 2;
    Some(runs.swap_remove(mid))
}

/// Runs the scenario `repeat` times and keeps the median run as the report.
pub fn run(root: &Path, a: &BenchArgs) -> Result<BenchReport, String> {
    let mut runs = Vec::new();
    for _ in 0..a.repeat {
        runs.push(run_once(root, a)?);
    }
    let report = median_report(runs).ok_or("no bench run")?;
    if a.repeat > 1 {
        let out = bench_dir(root, &a.venue).join(format!("{}.json", a.report_name()));
        std::fs::write(
            &out,
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        println!(
            "median of {} runs: p95 {:.2} ms",
            a.repeat, report.frame_p95_ms
        );
    }
    Ok(report)
}

/// The mock's background traffic for `scenario`: `idle-live` adds the visible live sensor
/// on top of more noise (P4.1.2).
pub fn noise_for(scenario: &str) -> NoiseTraffic {
    let live = scenario == "idle-live";
    let (rate, count) = if live { NOISE_LIVE } else { NOISE };
    NoiseTraffic {
        changes_per_sec: rate,
        entity_prefix: "sensor.bench_noise_".into(),
        entity_count: count,
        live: live.then(|| (crate::gen_house::BENCH_LIVE_SENSOR.to_string(), 1)),
    }
}

fn run_once(root: &Path, a: &BenchArgs) -> Result<BenchReport, String> {
    let house =
        floorlight_house::io::load(&a.house).map_err(|e| format!("{}: {e}", a.house.display()))?;
    let bin = match &a.bin {
        Some(b) => b.clone(),
        None => {
            let status = Command::new(env!("CARGO"))
                .args(["build", "--release", "-p", "floorlight-app"])
                .current_dir(root)
                .status()
                .map_err(|e| format!("cargo build: {e}"))?;
            if !status.success() {
                return Err("building the release binary failed".into());
            }
            root.join("target/release/floorlight")
        }
    };

    let mock = MockHa::start(Scenario {
        entities: mock_entities_for(&house, &a.scenario),
        noise: Some(noise_for(&a.scenario)),
        ..Scenario::default()
    });

    let dir = bench_dir(root, &a.venue);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = std::env::temp_dir().join(format!("floorlight-bench-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let creds = tmp.join("credentials.toml");
    write_private(
        &creds,
        &format!("[home_assistant]\ntoken = \"{}\"\n", mock.token()),
    )?;
    let out = dir.join(format!("{}.json", a.report_name()));
    let _ = std::fs::remove_file(&out);

    let started = Instant::now();
    let flip = (a.scenario == "toggle")
        .then(|| flip_target(&house))
        .flatten();
    let stop = AtomicBool::new(false);
    let status = std::thread::scope(|scope| {
        if let Some(id) = &flip {
            let (mock, stop) = (&mock, &stop);
            scope.spawn(move || {
                // outside changes every 300 ms, between the app's taps
                std::thread::sleep(Duration::from_millis(2_150));
                let mut on = false;
                while !stop.load(Ordering::Acquire) {
                    on = !on;
                    mock.set_state(id, if on { "on" } else { "off" });
                    std::thread::sleep(Duration::from_millis(300));
                }
            });
        }
        let mut cmd = Command::new(&bin);
        cmd.args(["--bench", &a.scenario, "--size", &a.size, "--house"])
            .arg(&a.house);
        if a.remote {
            cmd.arg("--remote");
        }
        if let Some(q) = &a.quality {
            cmd.args(["--quality", q]);
        }
        if let Some(c) = &a.connect {
            cmd.args(["--connect", c]);
        }
        if a.connect.is_none() {
            cmd.env("FLOORLIGHT_HA_URL", &mock.url)
                .env("FLOORLIGHT_CREDENTIALS", &creds);
        } else {
            // a real hub: its HA, and this machine's pairing in credentials.toml
            cmd.env_remove("FLOORLIGHT_HA_URL")
                .env_remove("FLOORLIGHT_CREDENTIALS");
        }
        let status = cmd
            .env("FLOORLIGHT_BENCH_OUT", &out)
            .env("FLOORLIGHT_LOG", "warn")
            .status();
        stop.store(true, Ordering::Release);
        status
    })
    .map_err(|e| format!("{}: {e}", bin.display()))?;
    let _ = std::fs::remove_dir_all(&tmp);
    if !status.success() {
        return Err(format!(
            "floorlight --bench {} failed: {status}",
            a.scenario
        ));
    }
    let text = std::fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut report: BenchReport = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    report.venue = a.venue.clone();
    std::fs::write(
        &out,
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{} on {} ({}, {}x{}): {} frames, p50 {:.2} ms, p95 {:.2} ms, rss {:.0} MiB, gpu {:.1} MiB, {:.1} s total",
        report.scenario,
        report.venue,
        report.backend,
        report.resolution.0,
        report.resolution.1,
        report.frames,
        report.frame_p50_ms,
        report.frame_p95_ms,
        report.rss_mb,
        report.gpu_mb,
        started.elapsed().as_secs_f32()
    );
    if let Some(f) = report.idle_frames {
        println!(
            "  idle frames {f}, cpu {}",
            report
                .cpu_percent
                .map_or_else(|| "–".into(), |c| format!("{c:.2} %"))
        );
    }
    if let Some(v) = report.input_to_present_p95_ms {
        println!("  input → present p95 {v:.2} ms");
    }
    if let Some(v) = report.ui_cpu_p95_ms {
        println!("  ui cpu p95 {v:.2} ms");
    }
    if let Some(v) = report.ws_to_present_p95_ms {
        println!("  ws → present p95 {v:.2} ms");
    }
    Ok(report)
}

/// Writes a file readable by the owner only (the app refuses looser credentials).
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    #[test]
    fn args_need_scenario_and_venue() {
        let it = |v: &[&str]| {
            v.iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .into_iter()
        };
        assert!(parse(&root(), it(&["--venue", "mac"])).is_err());
        assert!(parse(&root(), it(&["--scenario", "idle"])).is_err());
        let a = parse(
            &root(),
            it(&["--scenario", "orbit", "--venue", "mac", "--size", "800x600"]),
        )
        .unwrap();
        assert_eq!(a.size, "800x600");
        assert!(a.house.ends_with("examples/houses/bench.ron"));
    }

    #[test]
    fn repeat_flag() {
        let it = |v: &[&str]| {
            v.iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .into_iter()
        };
        let a = parse(&root(), it(&["--scenario", "orbit", "--venue", "lavapipe"])).unwrap();
        assert_eq!(a.repeat, 1);
        let a = parse(
            &root(),
            it(&[
                "--scenario",
                "orbit",
                "--venue",
                "lavapipe",
                "--repeat",
                "3",
            ]),
        )
        .unwrap();
        assert_eq!(a.repeat, 3);
        assert!(
            parse(
                &root(),
                it(&[
                    "--scenario",
                    "orbit",
                    "--venue",
                    "lavapipe",
                    "--repeat",
                    "0"
                ])
            )
            .is_err()
        );
    }

    /// Shared CI runners are noisy: with `--repeat`, the run with the median frame p95 is
    /// the report (the budget itself is unchanged).
    #[test]
    fn median_run_is_reported() {
        let r = |p95: f32, frames: u64| BenchReport {
            scenario: "orbit".into(),
            frame_p95_ms: p95,
            frames,
            ..BenchReport::default()
        };
        let m = median_report(vec![r(42.9, 1), r(23.0, 2), r(25.0, 3)]).unwrap();
        assert_eq!((m.frame_p95_ms, m.frames), (25.0, 3));
        let m = median_report(vec![r(7.0, 1)]).unwrap();
        assert_eq!(m.frames, 1);
        assert!(median_report(vec![]).is_none());
    }

    /// P5.3.2: `--quality` goes to the app and into the report's file name.
    #[test]
    fn quality_flag() {
        let it = |v: &[&str]| {
            v.iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .into_iter()
        };
        let a = parse(
            &root(),
            it(&["--scenario", "orbit", "--venue", "mac", "--quality", "low"]),
        )
        .unwrap();
        assert_eq!(a.quality.as_deref(), Some("low"));
        assert_eq!(a.report_name(), "orbit-low");
        // ADR 0065: the phone tier can be benched too
        let a = parse(
            &root(),
            it(&[
                "--scenario",
                "orbit",
                "--venue",
                "mac",
                "--quality",
                "mobile",
            ]),
        )
        .unwrap();
        assert_eq!(a.report_name(), "orbit-mobile");
        assert!(
            parse(
                &root(),
                it(&["--scenario", "orbit", "--venue", "mac", "--quality", "x"])
            )
            .is_err()
        );
    }

    /// P5.1.1: `orbit-lit` turns every bound light on at full brightness (warm white).
    #[test]
    fn orbit_lit_turns_every_light_on() {
        let house = floorlight_house::io::load(&root().join("examples/houses/bench.ron")).unwrap();
        let e = mock_entities_for(&house, "orbit-lit");
        let lights: Vec<_> = e
            .iter()
            .filter(|m| m.entity_id.starts_with("light."))
            .collect();
        assert_eq!(lights.len(), 40);
        for m in lights {
            assert_eq!(m.state, "on");
            assert_eq!(
                m.attributes.get("brightness"),
                Some(&serde_json::json!(255))
            );
        }
        assert!(
            mock_entities_for(&house, "orbit")
                .iter()
                .all(|m| m.state != "on")
        );
        let it = ["--scenario", "orbit-lit", "--venue", "mac"].map(String::from);
        assert_eq!(
            parse(&root(), it.into_iter()).unwrap().scenario,
            "orbit-lit"
        );
    }

    #[test]
    fn bench_house_bindings_become_mock_entities() {
        let house = floorlight_house::io::load(&root().join("examples/houses/bench.ron")).unwrap();
        let e = mock_entities(&house);
        assert!(e.len() >= 100, "{}", e.len());
        assert!(
            e.iter()
                .any(|m| m.entity_id == "light.bench_0" && m.state == "off")
        );
        assert!(
            e.iter()
                .all(|m| !m.entity_id.starts_with("sensor.bench_noise_"))
        );
    }

    #[test]
    fn idle_live_adds_the_live_sensor() {
        let n = noise_for("idle-live");
        assert_eq!((n.changes_per_sec, n.entity_count), NOISE_LIVE);
        assert_eq!(
            n.live,
            Some((crate::gen_house::BENCH_LIVE_SENSOR.to_string(), 1))
        );
        assert_eq!(noise_for("idle").live, None);
        let args = ["--scenario", "idle-live", "--venue", "mac"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        assert!(parse(&root(), args.into_iter()).is_ok());
    }
}
