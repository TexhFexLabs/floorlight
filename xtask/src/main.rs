//! Developer tasks: bench runner, budget checker, generators, docker tests.

mod docker;
mod gen_house;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None | Some("help" | "--help" | "-h") => {
            println!(
                "usage: cargo xtask <command>\n\ncommands:\n  \
                 docker-test      run fmt, clippy and test in the Linux CI container (lavapipe)\n  \
                 gen-bench-house  write examples/houses/bench.ron (deterministic, seed 42)\n  \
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
