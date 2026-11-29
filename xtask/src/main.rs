//! Developer tasks: bench runner, budget checker, generators, docker tests.

mod bench;
mod budget;
mod docker;
mod gen_house;
mod web;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None | Some("help" | "--help" | "-h") => {
            println!(
                "usage: cargo xtask <command>\n\ncommands:\n  \
                 bench            --scenario idle|orbit|toggle|startup --venue <v> [--house <ron>] [--size WxH] [--bin <path>] [--repeat <n>]\n  \
                 budget-check     --venue <v> [--dir <reports>] [--baseline <dir>]\n  \
                 size-check       <binary>: release binary against the size budget\n  \
                 docker-test      run fmt, clippy and test in the Linux CI container (lavapipe)\n  \
                 gen-bench-house  write examples/houses/bench.ron (deterministic, seed 42)\n  \
                 web-build        [--dev]: the browser client in dist/\n  \
                 help             show this message"
            );
            ExitCode::SUCCESS
        }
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
