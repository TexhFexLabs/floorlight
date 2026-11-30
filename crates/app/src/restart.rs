//! Restarting with new startup settings (P6.1.1, decision D3): the role and the hub come
//! from `config.toml` then, so `--role` and `--connect` are dropped from the arguments,
//! but only when a role is stored (phase 6 review M5); else the command line's stay.

/// The arguments for the restarted process: `args` without `--role <v>` and
/// `--connect <v>` when `stored_role` (the device settings name a startup role).
pub fn restart_args(args: &[String], stored_role: bool) -> Vec<String> {
    if !stored_role {
        return args.to_vec();
    }
    let mut out = Vec::with_capacity(args.len());
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a == "--role" || a == "--connect" {
            skip = true;
            continue;
        }
        out.push(a.clone());
    }
    out
}

/// Replaces this process with a fresh one (Unix `exec`: locks and ports close with this
/// image, so the new one can take them). Returns only if that failed.
pub fn restart_now(stored_role: bool) {
    let Ok(exe) = std::env::current_exe() else {
        tracing::error!("cannot find the executable to restart");
        return;
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cmd = std::process::Command::new(exe);
    cmd.args(restart_args(&args, stored_role));
    tracing::info!("restarting with the stored startup settings");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = cmd.exec();
        tracing::error!(error = %e, "restart failed");
    }
    #[cfg(not(unix))]
    match cmd.spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => tracing::error!(error = %e, "restart failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_and_connect_are_dropped() {
        let a: Vec<String> = [
            "--kiosk",
            "--role",
            "client",
            "--connect",
            "h:1",
            "--house",
            "x.ron",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(restart_args(&a, true), ["--kiosk", "--house", "x.ron"]);
        // no stored role: the command line's role and hub stay (review M5)
        assert_eq!(restart_args(&a, false), a);
    }
}
