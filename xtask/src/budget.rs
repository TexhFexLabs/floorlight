//! `cargo xtask budget-check`: compares bench reports with `budgets.toml` (SPEC §7).
//!
//! Venue modes:
//! - `absolute` (default): every metric against its budget;
//! - `relative`: against a baseline from `main`, failing on more than `regression_pct`;
//! - `report-only`: print, never fail.

use std::collections::BTreeMap;
use std::path::Path;

use floorlight_core::BenchReport;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Budgets {
    pub venue: BTreeMap<String, VenueBudget>,
    pub global: Global,
}

#[derive(Debug, Deserialize)]
pub struct Global {
    pub rss_max_mb: f32,
    pub binary_mb: f32,
}

#[derive(Debug, Default, Deserialize)]
pub struct VenueBudget {
    pub mode: Option<String>,
    pub regression_pct: Option<f32>,
    pub tap_to_present_p95_ms: Option<f32>,
    pub ws_to_present_p95_ms: Option<f32>,
    pub orbit_frame_p95_ms: Option<f32>,
    /// `orbit-ultra` (ADR 0045): the Mac venue only, report-only.
    pub orbit_ultra_frame_p95_ms: Option<f32>,
    /// `ui-anim` (P8.2.1, ADR 0042): UI-only blit + egui frame time.
    pub ui_frame_p95_ms: Option<f32>,
    /// `ui-anim` on a low-power iGPU (the ADR 0049 class, `BenchReport::low_power_igpu`):
    /// no dropped frame at 60 Hz (ADR 0050). Without it, `ui_frame_p95_ms` applies.
    pub ui_frame_low_power_igpu_p95_ms: Option<f32>,
    pub idle_frames: Option<u64>,
    pub idle_cpu_percent: Option<f32>,
    /// `idle-live` (P4.1.2): frames per second and CPU with live traffic.
    pub idle_live_frames_per_s: Option<f32>,
    pub idle_live_cpu_percent: Option<f32>,
    pub rss_mb: Option<f32>,
    pub startup_ms: Option<f32>,
    /// `toggle-remote` input → present p95 may exceed the local `toggle` p95 by this much
    /// (P3.2.1: the LAN adds at most 5 ms).
    pub toggle_remote_extra_ms: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Absolute,
    Relative,
    ReportOnly,
}

impl VenueBudget {
    pub fn mode(&self) -> Result<Mode, String> {
        match self.mode.as_deref() {
            None | Some("absolute") => Ok(Mode::Absolute),
            Some("relative") => Ok(Mode::Relative),
            Some("report-only") => Ok(Mode::ReportOnly),
            Some(other) => Err(format!("unknown budget mode `{other}`")),
        }
    }
}

/// Reads one measurement from a report.
type Metric = fn(&BenchReport) -> Option<f32>;

/// One line of the result table.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub scenario: String,
    pub metric: &'static str,
    /// The budget or the baseline-derived limit; `None` in report-only mode.
    pub limit: Option<f32>,
    /// `None` when the report lacks the measurement.
    pub value: Option<f32>,
    pub ok: bool,
}

/// The metrics a scenario is judged by, with the matching budget field.
fn metrics(r: &BenchReport, b: &VenueBudget) -> Vec<(&'static str, Option<f32>, Option<f32>)> {
    let mut m = Vec::new();
    match r.scenario.as_str() {
        "toggle" => {
            m.push((
                "input_to_present_p95_ms",
                r.input_to_present_p95_ms,
                b.tap_to_present_p95_ms,
            ));
            m.push((
                "ws_to_present_p95_ms",
                r.ws_to_present_p95_ms,
                b.ws_to_present_p95_ms,
            ));
            // report only (review M11): the HA round trip is not floorlight's budget
            if r.tap_to_confirmed_p95_ms.is_some() {
                m.push(("tap_to_confirmed_p95_ms", r.tap_to_confirmed_p95_ms, None));
            }
        }
        "orbit-ultra" => {
            m.push((
                "frame_p95_ms",
                Some(r.frame_p95_ms),
                b.orbit_ultra_frame_p95_ms,
            ));
        }
        // every lamp on (P5.1.1) keeps the orbit budget
        "orbit" | "orbit-lit" => {
            m.push(("frame_p95_ms", Some(r.frame_p95_ms), b.orbit_frame_p95_ms));
            // frames that re-render the sun's shadow map (P5.2.2): report only
            if r.shadow_frame_p95_ms.is_some() {
                m.push(("shadow_frame_p95_ms", r.shadow_frame_p95_ms, None));
                m.push(("shadow_renders", r.shadow_renders.map(|n| n as f32), None));
            }
        }
        "idle" => {
            m.push((
                "idle_frames",
                r.idle_frames.map(|f| f as f32),
                b.idle_frames.map(|f| f as f32),
            ));
            m.push(("cpu_percent", r.cpu_percent, b.idle_cpu_percent));
        }
        "idle-live" => {
            m.push(("frames_per_s", r.frames_per_s, b.idle_live_frames_per_s));
            m.push(("cpu_percent", r.cpu_percent, b.idle_live_cpu_percent));
        }
        "startup" => m.push(("startup_ms", r.startup_ms, b.startup_ms)),
        "ui-anim" => {
            // ADR 0050: the governor clocks a low-power iGPU down on UI-only frames
            let limit = match r.low_power_igpu {
                Some(true) => b.ui_frame_low_power_igpu_p95_ms.or(b.ui_frame_p95_ms),
                _ => b.ui_frame_p95_ms,
            };
            m.push(("frame_p95_ms", Some(r.frame_p95_ms), limit));
            if r.scene_renders.is_some() {
                m.push(("scene_renders", r.scene_renders.map(|n| n as f32), None));
            }
        }
        _ => {}
    }
    m.push(("rss_mb", Some(r.rss_mb), b.rss_mb));
    m
}

/// Values below this are noise in relative mode (a 0.1 % → 0.2 % CPU jump is not a 100 %
/// regression).
fn noise_floor(metric: &str) -> f32 {
    match metric {
        "cpu_percent" => 0.5,
        "idle_frames" => 0.0,
        "frames_per_s" => 0.2,
        "rss_mb" => 5.0,
        _ => 0.5, // milliseconds
    }
}

/// Metrics that are measured and shown but never gated.
const REPORT_ONLY: [&str; 4] = [
    "tap_to_confirmed_p95_ms",
    "shadow_frame_p95_ms",
    "shadow_renders",
    "scene_renders",
];

pub fn check(
    budget: &VenueBudget,
    global: &Global,
    reports: &[BenchReport],
    baseline: Option<&[BenchReport]>,
) -> Result<Vec<Row>, String> {
    let mode = budget.mode()?;
    let mut rows = Vec::new();
    for r in reports {
        for (metric, value, abs_limit) in metrics(r, budget) {
            let limit = match mode {
                Mode::ReportOnly => None,
                _ if REPORT_ONLY.contains(&metric) => None,
                Mode::Absolute => abs_limit,
                Mode::Relative => {
                    let pct = budget.regression_pct.unwrap_or(20.0);
                    baseline
                        .and_then(|b| b.iter().find(|x| x.scenario == r.scenario))
                        .and_then(|base| {
                            metrics(base, budget)
                                .into_iter()
                                .find(|(m, _, _)| *m == metric)
                                .and_then(|(_, v, _)| v)
                        })
                        .map(|base| (base * (1.0 + pct / 100.0)).max(base + noise_floor(metric)))
                }
            };
            let ok = match (mode, limit, value) {
                (Mode::ReportOnly, _, _) => true,
                // no budget for this metric (or no baseline yet): informational
                (_, None, _) => true,
                // a budget exists but nothing was measured: that is a failure
                (_, Some(_), None) => false,
                (_, Some(l), Some(v)) => v <= l,
            };
            rows.push(Row {
                scenario: r.scenario.clone(),
                metric,
                limit,
                value,
                ok,
            });
        }
        // relative to the local toggle of the same run (P3.2.1)
        // (tap → present is optimistic; ws → present includes the hub hop)
        if r.scenario == "toggle-remote" {
            let local = reports.iter().find(|x| x.scenario == "toggle");
            let pairs: [(&'static str, Metric); 2] = [
                ("input_to_present_p95_ms", |x| x.input_to_present_p95_ms),
                ("ws_to_present_p95_ms", |x| x.ws_to_present_p95_ms),
            ];
            for (metric, get) in pairs {
                let limit = match (mode, budget.toggle_remote_extra_ms, local.and_then(get)) {
                    (Mode::Absolute, Some(extra), Some(l)) => Some(l + extra),
                    _ => None,
                };
                let value = get(r);
                rows.push(Row {
                    scenario: r.scenario.clone(),
                    metric,
                    limit,
                    value,
                    ok: match (limit, value) {
                        (None, _) => true,
                        (Some(_), None) => false,
                        (Some(l), Some(v)) => v <= l,
                    },
                });
            }
        }
        // the hard RAM ceiling holds everywhere
        if mode != Mode::ReportOnly {
            rows.push(Row {
                scenario: r.scenario.clone(),
                metric: "rss_max_mb",
                limit: Some(global.rss_max_mb),
                value: Some(r.rss_mb),
                ok: r.rss_mb <= global.rss_max_mb,
            });
        }
    }
    if mode == Mode::Absolute {
        for scenario in budgeted_scenarios(budget) {
            if !reports.iter().any(|r| r.scenario == scenario) {
                rows.push(Row {
                    scenario: scenario.into(),
                    metric: "report",
                    limit: None,
                    value: None,
                    ok: false,
                });
            }
        }
    }
    Ok(rows)
}

/// The scenarios a venue has a scenario-specific budget for.
fn budgeted_scenarios(b: &VenueBudget) -> Vec<&'static str> {
    let mut s = Vec::new();
    if b.tap_to_present_p95_ms.is_some() || b.ws_to_present_p95_ms.is_some() {
        s.push("toggle");
    }
    if b.orbit_frame_p95_ms.is_some() {
        s.push("orbit");
        s.push("orbit-lit");
    }
    if b.orbit_ultra_frame_p95_ms.is_some() {
        s.push("orbit-ultra");
    }
    if b.idle_frames.is_some() || b.idle_cpu_percent.is_some() {
        s.push("idle");
    }
    if b.idle_live_frames_per_s.is_some() || b.idle_live_cpu_percent.is_some() {
        s.push("idle-live");
    }
    if b.startup_ms.is_some() {
        s.push("startup");
    }
    if b.ui_frame_p95_ms.is_some() {
        s.push("ui-anim");
    }
    s
}

pub fn load_budgets(path: &Path) -> Result<Budgets, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every `*.json` report in `dir`, sorted by scenario.
pub fn load_reports(dir: &Path) -> Result<Vec<BenchReport>, String> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries {
        let path = e.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|x| x == "json") {
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            out.push(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?);
        }
    }
    out.sort_by(|a: &BenchReport, b| a.scenario.cmp(&b.scenario));
    Ok(out)
}

pub fn print_table(venue: &str, rows: &[Row]) {
    let fmt = |v: Option<f32>| v.map_or_else(|| "–".to_owned(), |v| format!("{v:.2}"));
    println!("budget check: venue {venue}");
    println!(
        "{:<9} {:<26} {:>10} {:>10}  result",
        "scenario", "metric", "value", "limit"
    );
    for r in rows {
        println!(
            "{:<9} {:<26} {:>10} {:>10}  {}",
            r.scenario,
            r.metric,
            fmt(r.value),
            fmt(r.limit),
            if r.ok { "ok" } else { "FAIL" }
        );
    }
}

/// Size of a release binary against `global.binary_mb`.
pub fn size_check(global: &Global, bytes: u64) -> Result<f32, String> {
    let mb = bytes as f32 / (1024.0 * 1024.0);
    if mb <= global.binary_mb {
        Ok(mb)
    } else {
        Err(format!(
            "binary is {mb:.1} MiB, budget {:.0} MiB",
            global.binary_mb
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global() -> Global {
        Global {
            rss_max_mb: 500.0,
            binary_mb: 40.0,
        }
    }

    fn orbit(p95: f32) -> BenchReport {
        BenchReport {
            scenario: "orbit".into(),
            frame_p95_ms: p95,
            rss_mb: 100.0,
            ..BenchReport::default()
        }
    }

    #[test]
    fn repo_budgets_parse() {
        let b =
            load_budgets(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../budgets.toml")).unwrap();
        assert_eq!(b.venue["zimaboard"].orbit_frame_p95_ms, Some(16.7));
        assert_eq!(b.venue["zimaboard"].ui_frame_p95_ms, Some(8.3));
        assert_eq!(
            b.venue["zimaboard"].ui_frame_low_power_igpu_p95_ms,
            Some(16.7)
        );
        assert_eq!(b.venue["pi5"].ui_frame_p95_ms, Some(16.7));
        assert_eq!(b.venue["pi4"].ui_frame_p95_ms, Some(16.7));
        assert_eq!(b.venue["lavapipe"].mode().unwrap(), Mode::ReportOnly);
        assert_eq!(b.venue["mac"].mode().unwrap(), Mode::ReportOnly);
        assert_eq!(b.global.binary_mb, 40.0);
    }

    /// ADR 0050: UI-only frames on a low-power iGPU (the ADR 0049 class) are judged by
    /// "no dropped frame at 60 Hz"; every other adapter keeps 8.3 ms.
    #[test]
    fn ui_anim_limit_follows_the_adapter_class() {
        let b = VenueBudget {
            ui_frame_p95_ms: Some(8.3),
            ui_frame_low_power_igpu_p95_ms: Some(16.7),
            ..VenueBudget::default()
        };
        let ui = |backend: &str, low_power: Option<bool>| BenchReport {
            scenario: "ui-anim".into(),
            backend: backend.into(),
            low_power_igpu: low_power,
            frame_p95_ms: 9.4,
            rss_mb: 100.0,
            ..BenchReport::default()
        };
        let frame = |rows: Vec<Row>| {
            rows.into_iter()
                .find(|r| r.scenario == "ui-anim" && r.metric == "frame_p95_ms")
                .unwrap()
        };
        let zima = ui("Vulkan Intel(R) HD Graphics 500 (APL 2)", Some(true));
        let row = frame(check(&b, &global(), &[zima], None).unwrap());
        assert_eq!(row.limit, Some(16.7));
        assert!(row.ok, "{row:?}");
        let other = ui("Vulkan Intel(R) Iris(R) Xe Graphics", Some(false));
        let row = frame(check(&b, &global(), &[other], None).unwrap());
        assert_eq!(row.limit, Some(8.3));
        assert!(!row.ok, "{row:?}");
        // a report from before ADR 0050 has no class: the strict limit
        let old = ui("Vulkan Intel(R) HD Graphics 500 (APL 2)", None);
        assert_eq!(
            frame(check(&b, &global(), &[old], None).unwrap()).limit,
            Some(8.3)
        );
    }

    /// P5.2.2: shadow-map frames are reported next to the orbit, without a limit.
    #[test]
    fn shadow_frames_are_report_only() {
        let b = VenueBudget {
            orbit_frame_p95_ms: Some(16.7),
            ..VenueBudget::default()
        };
        let r = BenchReport {
            shadow_frame_p95_ms: Some(40.0),
            shadow_renders: Some(9),
            ..orbit(10.0)
        };
        let rows = check(&b, &global(), &[r], None).unwrap();
        let row = rows
            .iter()
            .find(|r| r.metric == "shadow_frame_p95_ms")
            .expect("reported");
        assert_eq!((row.value, row.limit, row.ok), (Some(40.0), None, true));
    }

    /// P5.1.1: `orbit-lit` (every lamp on) has the orbit budget, and a missing report fails.
    #[test]
    fn orbit_lit_uses_the_orbit_budget() {
        let b = VenueBudget {
            orbit_frame_p95_ms: Some(16.7),
            ..VenueBudget::default()
        };
        let lit = |p95| BenchReport {
            scenario: "orbit-lit".into(),
            ..orbit(p95)
        };
        let rows = check(&b, &global(), &[orbit(10.0), lit(17.0)], None).unwrap();
        let bad: Vec<_> = rows.iter().filter(|r| !r.ok).collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(
            (bad[0].scenario.as_str(), bad[0].metric),
            ("orbit-lit", "frame_p95_ms")
        );
        let rows = check(&b, &global(), &[orbit(10.0)], None).unwrap();
        assert!(
            rows.iter()
                .any(|r| r.scenario == "orbit-lit" && r.metric == "report" && !r.ok)
        );
    }

    #[test]
    fn budget_check_fails_on_exceeded_value() {
        let b = VenueBudget {
            orbit_frame_p95_ms: Some(16.7),
            rss_mb: Some(250.0),
            ..VenueBudget::default()
        };
        let lit = BenchReport {
            scenario: "orbit-lit".into(),
            ..orbit(16.0)
        };
        let rows = check(&b, &global(), &[orbit(16.0), lit.clone()], None).unwrap();
        assert!(rows.iter().all(|r| r.ok));
        let rows = check(&b, &global(), &[orbit(17.0), lit], None).unwrap();
        let bad: Vec<_> = rows.iter().filter(|r| !r.ok).collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].metric, "frame_p95_ms");
    }

    #[test]
    fn missing_measurement_fails_when_budgeted() {
        let b = VenueBudget {
            tap_to_present_p95_ms: Some(20.0),
            ..VenueBudget::default()
        };
        let toggle = BenchReport {
            scenario: "toggle".into(),
            ..BenchReport::default()
        };
        let rows = check(&b, &global(), &[toggle], None).unwrap();
        let tap = rows
            .iter()
            .find(|r| r.metric == "input_to_present_p95_ms")
            .unwrap();
        assert!(!tap.ok);
    }

    /// Phase 1 review M7: a budgeted scenario without a report is a failure in absolute
    /// mode, not a silent pass.
    #[test]
    fn missing_report_fails_absolute() {
        let b = VenueBudget {
            orbit_frame_p95_ms: Some(16.7),
            idle_frames: Some(0),
            ..VenueBudget::default()
        };
        let rows = check(&b, &global(), &[orbit(10.0)], None).unwrap();
        let idle = rows
            .iter()
            .find(|r| r.scenario == "idle")
            .expect("a row for the missing idle report");
        assert!(!idle.ok);
        assert_eq!(idle.value, None);
        // no budget for toggle/startup: no row
        assert!(
            rows.iter()
                .all(|r| r.scenario != "toggle" && r.scenario != "startup")
        );
        // relative and report-only modes do not invent rows
        let rel = VenueBudget {
            mode: Some("relative".into()),
            orbit_frame_p95_ms: Some(16.7),
            idle_frames: Some(0),
            ..VenueBudget::default()
        };
        let rows = check(&rel, &global(), &[orbit(10.0)], None).unwrap();
        assert!(rows.iter().all(|r| r.scenario != "idle"));
    }

    #[test]
    fn relative_mode_allows_19pct_fails_21pct() {
        let b = VenueBudget {
            mode: Some("relative".into()),
            regression_pct: Some(20.0),
            ..VenueBudget::default()
        };
        let base = [orbit(10.0)];
        let ok = check(&b, &global(), &[orbit(11.9)], Some(&base)).unwrap();
        assert!(ok.iter().all(|r| r.ok), "{ok:?}");
        let bad = check(&b, &global(), &[orbit(12.1)], Some(&base)).unwrap();
        assert!(bad.iter().any(|r| !r.ok && r.metric == "frame_p95_ms"));
    }

    #[test]
    fn relative_mode_without_baseline_only_reports() {
        let b = VenueBudget {
            mode: Some("relative".into()),
            ..VenueBudget::default()
        };
        let rows = check(&b, &global(), &[orbit(99.0)], None).unwrap();
        assert!(rows.iter().all(|r| r.ok));
    }

    #[test]
    fn report_only_never_fails() {
        let b = VenueBudget {
            mode: Some("report-only".into()),
            orbit_frame_p95_ms: Some(1.0),
            ..VenueBudget::default()
        };
        let mut huge = orbit(99.0);
        huge.rss_mb = 9999.0;
        assert!(
            check(&b, &global(), &[huge], None)
                .unwrap()
                .iter()
                .all(|r| r.ok)
        );
    }

    #[test]
    fn hard_ram_ceiling() {
        let b = VenueBudget::default();
        let mut r = orbit(1.0);
        r.rss_mb = 600.0;
        let rows = check(&b, &global(), &[r], None).unwrap();
        assert!(rows.iter().any(|r| r.metric == "rss_max_mb" && !r.ok));
    }

    #[test]
    fn remote_toggle_is_judged_against_the_local_one() {
        let b = VenueBudget {
            toggle_remote_extra_ms: Some(5.0),
            ..VenueBudget::default()
        };
        let toggle = |name: &str, ms: f32| BenchReport {
            scenario: name.into(),
            input_to_present_p95_ms: Some(ms),
            ..orbit(1.0)
        };
        let rows = check(
            &b,
            &global(),
            &[toggle("toggle", 10.0), toggle("toggle-remote", 14.9)],
            None,
        )
        .unwrap();
        let remote = rows
            .iter()
            .find(|r| r.scenario == "toggle-remote" && r.metric == "input_to_present_p95_ms")
            .unwrap();
        assert_eq!(remote.limit, Some(15.0));
        assert!(remote.ok);
        let rows = check(
            &b,
            &global(),
            &[toggle("toggle", 10.0), toggle("toggle-remote", 15.1)],
            None,
        )
        .unwrap();
        assert!(rows.iter().any(|r| r.scenario == "toggle-remote" && !r.ok));
        // without the local run there is nothing to compare with
        let rows = check(&b, &global(), &[toggle("toggle-remote", 99.0)], None).unwrap();
        assert!(rows.iter().all(|r| r.scenario != "toggle-remote"
            || r.metric != "input_to_present_p95_ms"
            || r.ok));
    }

    #[test]
    fn idle_live_rows_and_report_only_confirm() {
        let b = VenueBudget {
            idle_live_frames_per_s: Some(1.0),
            idle_live_cpu_percent: Some(2.0),
            tap_to_present_p95_ms: Some(20.0),
            ..VenueBudget::default()
        };
        let live = BenchReport {
            scenario: "idle-live".into(),
            frames_per_s: Some(0.9),
            cpu_percent: Some(2.5),
            ..orbit(1.0)
        };
        let rows = check(&b, &global(), &[live], None).unwrap();
        let fps = rows.iter().find(|r| r.metric == "frames_per_s").unwrap();
        assert_eq!((fps.limit, fps.ok), (Some(1.0), true));
        let cpu = rows
            .iter()
            .find(|r| r.scenario == "idle-live" && r.metric == "cpu_percent")
            .unwrap();
        assert_eq!((cpu.limit, cpu.ok), (Some(2.0), false));
        let toggle = BenchReport {
            scenario: "toggle".into(),
            input_to_present_p95_ms: Some(10.0),
            tap_to_confirmed_p95_ms: Some(900.0),
            ..orbit(1.0)
        };
        let rows = check(&b, &global(), &[toggle], None).unwrap();
        let confirm = rows
            .iter()
            .find(|r| r.metric == "tap_to_confirmed_p95_ms")
            .unwrap();
        assert_eq!(confirm.limit, None, "report-only");
        assert!(confirm.ok);
        // a missing idle-live report fails where it has a budget
        assert!(rows.iter().any(|r| r.scenario == "idle-live" && !r.ok));
    }

    #[test]
    fn binary_size() {
        assert!(size_check(&global(), 39 << 20).is_ok());
        assert!(size_check(&global(), 41 << 20).is_err());
    }
}
