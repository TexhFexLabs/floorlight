//! `cargo xtask docker-test`: run the Linux CI checks inside a Debian container with lavapipe.

use std::path::Path;

/// Image tag built from `docker/Dockerfile.ci`.
pub const IMAGE: &str = "floorlight-ci";
/// Named volume that caches the cargo registry between runs.
pub const CARGO_CACHE_VOLUME: &str = "floorlight-cargo-registry";

/// The checks run inside the container; the same as the CI `fmt`, `clippy` and `test` jobs.
const SCRIPT: &str = "set -eu; \
cargo fmt --all --check; \
cargo clippy --workspace --all-targets --all-features -- -D warnings; \
cargo test --workspace";

/// Arguments for `docker build`.
pub fn build_args(repo: &Path) -> Vec<String> {
    let docker_dir = repo.join("docker");
    vec![
        "build".into(),
        "-t".into(),
        IMAGE.into(),
        "-f".into(),
        docker_dir.join("Dockerfile.ci").display().to_string(),
        docker_dir.display().to_string(),
    ]
}

/// Arguments for `docker run`. The container uses its own target dir so it never
/// mixes Linux artifacts with the host's.
pub fn run_args(repo: &Path) -> Vec<String> {
    vec![
        "run".into(),
        "--rm".into(),
        "-v".into(),
        format!("{}:/work", repo.display()),
        "-v".into(),
        format!("{CARGO_CACHE_VOLUME}:/usr/local/cargo/registry"),
        "-w".into(),
        "/work".into(),
        "-e".into(),
        "CARGO_TARGET_DIR=/work/target/docker".into(),
        "-e".into(),
        "WGPU_BACKEND=vulkan".into(),
        IMAGE.into(),
        "sh".into(),
        "-c".into(),
        SCRIPT.into(),
    ]
}

/// Builds the image and runs the checks. Returns `Err` with a message on failure.
pub fn docker_test(repo: &Path) -> Result<(), String> {
    run("docker", &build_args(repo))?;
    run("docker", &run_args(repo))
}

fn run(program: &str, args: &[String]) -> Result<(), String> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .map_err(|e| {
            format!("failed to start `{program}`: {e} (is Docker installed and running?)")
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` failed with {status}", args[0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_use_ci_dockerfile() {
        let args = build_args(Path::new("/repo"));
        assert_eq!(
            args,
            [
                "build",
                "-t",
                IMAGE,
                "-f",
                "/repo/docker/Dockerfile.ci",
                "/repo/docker"
            ]
        );
    }

    #[test]
    fn run_args_mount_repo_and_cache_and_use_separate_target_dir() {
        let args = run_args(Path::new("/repo"));
        let joined = args.join(" ");
        assert!(joined.starts_with("run --rm"));
        assert!(joined.contains("-v /repo:/work"));
        assert!(joined.contains(&format!(
            "-v {CARGO_CACHE_VOLUME}:/usr/local/cargo/registry"
        )));
        assert!(joined.contains("-e CARGO_TARGET_DIR=/work/target/docker"));
        assert!(joined.contains("-e WGPU_BACKEND=vulkan"));
        assert!(joined.contains(IMAGE));
        let script = args.last().unwrap();
        assert!(script.contains("cargo fmt --all --check"));
        assert!(
            script.contains("cargo clippy --workspace --all-targets --all-features -- -D warnings")
        );
        assert!(script.contains("cargo test --workspace"));
    }
}
