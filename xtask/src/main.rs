//! Developer tasks: bench runner, budget checker, generators, docker tests.

mod bench;
mod brand;
mod budget;
mod capture;
mod dist;
mod doc_links;
mod docker;
mod gen_house;
mod i18n;
mod icons;
mod macos_app;
mod web;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None | Some("help" | "--help" | "-h") => {
            println!(
                "usage: cargo xtask <command>\n\ncommands:\n  \
                 bench            --scenario idle|idle-live|orbit|toggle|startup --venue <v> [--house <ron>] [--size WxH] [--bin <path>] [--repeat <n>]\n  \
                 budget-check     --venue <v> [--dir <reports>] [--baseline <dir>]\n  \
                 size-check       <binary>: release binary against the size budget\n  \
                 docker-test      run fmt, clippy and test in the Linux CI container (lavapipe)\n  \
                 gen-bench-house  write examples/houses/bench.ron (deterministic, seed 42)\n  \
                 web-build        [--dev] [--demo]: the browser client in dist/ (or dist-demo/)\n  \
                 doc-links        relative links in README.md and docs/ resolve\n  \
                 dist             --target <triple> --bin <path>: release tarball in target/dist/\n  \
                 macos-app        --bin <path>: unsigned target/dist/floorlight.app and its zip\n  \
                 web-size-check   dist/size.json against the 5 MiB first-load budget\n  \
                 icons            [--check]: crates/ui/assets/icons/*.svg into ds/icons_gen.rs\n  \
                 brand            [--check]: app icon PNGs and floorlight.icns from assets/brand/*.svg\n  \
                 mock-ha          [--house <ron>]: a mock Home Assistant for manual tests (prints URL and token)\n  \
                 capture-ha       --out <file> [--entities <glob,…>] [--events <type,…>] [--minutes <n>]: redacted HA fixture (FLOORLIGHT_HA_URL)\n  \
                 help             show this message"
            );
            ExitCode::SUCCESS
        }
        Some("capture-ha") => match capture::parse(args).and_then(|a| capture::capture(&a)) {
            Ok(n) => {
                println!("{n} states and events captured");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("capture-ha: {e}");
                ExitCode::FAILURE
            }
        },
        Some("gen-bench-house") => match gen_house::write_bench_house(&repo_root()) {
            Ok(path) => {
                println!("wrote {}", path.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("gen-bench-house: {e}");
                ExitCode::FAILURE
            }
        },
        Some("docker-test") => match docker::docker_test(&repo_root()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker-test: {e}");
                ExitCode::FAILURE
            }
        },
        Some("bench") => report(
            bench::parse(&repo_root(), args).and_then(|a| bench::run(&repo_root(), &a).map(|_| ())),
        ),
        Some("budget-check") => report(budget_check(args)),
        Some("size-check") => report(size_check(args)),
        Some("web-build") => report(web::web_build(&repo_root(), args)),
        Some("dist") => report(dist::dist(&repo_root(), args)),
        Some("macos-app") => report(macos_app::macos_app(&repo_root(), args)),
        Some("doc-links") => report(doc_links::run(&repo_root())),
        Some("i18n-check") => report(i18n::run(&repo_root())),
        Some("icons") => report(icons::run(&repo_root(), args)),
        Some("brand") => report(brand::run(&repo_root(), args)),
        Some("web-size-check") => report(web::web_size_check(&repo_root())),
        Some("mock-ha") => report(mock_ha(args)),
        Some(other) => {
            eprintln!("unknown xtask command: {other}");
            ExitCode::FAILURE
        }
    }
}

/// The workspace root: xtask lives one level below it.
fn repo_root() -> std::path::PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_path_buf()
}

fn report(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

fn budget_check(mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let root = repo_root();
    let (mut venue, mut dir, mut baseline) = (None, None, None);
    while let Some(flag) = it.next() {
        let mut v = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--venue" => venue = Some(v()?),
            "--dir" => dir = Some(std::path::PathBuf::from(v()?)),
            "--baseline" => baseline = Some(std::path::PathBuf::from(v()?)),
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let venue = venue.ok_or("--venue is required")?;
    let budgets = budget::load_budgets(&root.join("budgets.toml"))?;
    let vb = budgets
        .venue
        .get(&venue)
        .ok_or_else(|| format!("budgets.toml has no venue `{venue}`"))?;
    let dir = dir.unwrap_or_else(|| bench::bench_dir(&root, &venue));
    let reports = budget::load_reports(&dir)?;
    if reports.is_empty() {
        return Err(format!("no reports in {}", dir.display()));
    }
    let base = match &baseline {
        Some(b) if b.is_dir() => Some(budget::load_reports(b)?),
        Some(b) => {
            println!("no baseline at {} yet; reporting only", b.display());
            None
        }
        None => None,
    };
    let rows = budget::check(vb, &budgets.global, &reports, base.as_deref())?;
    budget::print_table(&venue, &rows);
    let failed = rows.iter().filter(|r| !r.ok).count();
    if failed > 0 {
        return Err(format!("{failed} budget(s) exceeded"));
    }
    Ok(())
}

fn size_check(mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let bin = it.next().ok_or("size-check needs the binary path")?;
    let budgets = budget::load_budgets(&repo_root().join("budgets.toml"))?;
    let bytes = std::fs::metadata(&bin)
        .map_err(|e| format!("{bin}: {e}"))?
        .len();
    let mb = budget::size_check(&budgets.global, bytes)?;
    println!(
        "{bin}: {mb:.1} MiB (budget {:.0} MiB)",
        budgets.global.binary_mb
    );
    Ok(())
}

/// Runs a mock Home Assistant with the house's entities until Ctrl+C (manual tests of
/// the hub and the web client without a real HA).
fn mock_ha(mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let mut house = repo_root().join("examples/houses/minimal.ron");
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--house" => house = it.next().ok_or("--house needs a path")?.into(),
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let doc = std::fs::read_to_string(&house).map_err(|e| format!("{}: {e}", house.display()))?;
    let house = floorlight_house::from_ron_str(&doc).map_err(|e| e.to_string())?;
    let mock = floorlight_testkit::MockHa::start(floorlight_testkit::Scenario {
        entities: bench::mock_entities(&house),
        ..floorlight_testkit::Scenario::default()
    });
    println!(
        "mock HA at {} (token `{}`); Ctrl+C stops it",
        mock.url,
        mock.token()
    );
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
