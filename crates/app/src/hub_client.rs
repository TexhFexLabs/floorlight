//! The client role (P3.2.1): the link itself lives in `floorlight-link` (shared with the
//! iOS app, ADR 0071); this module adds what needs this binary's files.

pub use floorlight_link::hub_client::*;

/// `floorlight pair` (no window): reads the hub's fingerprint, checks it against
/// `expected` or asks `confirm` with it (formatted as the hub prints it), then pairs and
/// stores `[hub]` in `credentials`. Nothing is sent before the fingerprint is accepted.
pub fn pair_headless(
    target: &HubTarget,
    code: &str,
    name: &str,
    expected: Option<[u8; 32]>,
    confirm: impl FnOnce(&str) -> bool,
    credentials: &std::path::Path,
) -> Result<floorlight_protocol::Role, String> {
    let fp = probe_fingerprint(target)?;
    let shown = floorlight_hub::pairing::format_fingerprint(&fp);
    match expected {
        Some(e) if e != fp => {
            return Err(format!(
                "the hub's certificate {shown} does not match the given fingerprint"
            ));
        }
        Some(_) => {}
        None if !confirm(&shown) => return Err("pairing cancelled".into()),
        None => {}
    }
    let res = pair(target, fp, code, name)?;
    crate::credentials::save_hub(
        credentials,
        &crate::credentials::HubCredentials {
            address: target.address(),
            token: res.token.to_string(),
            fingerprint: fp,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(res.role)
}
