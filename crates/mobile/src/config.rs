//! What the Swift host passes at start (ADR 0071): one JSON object, so the C ABI stays a
//! single string. The hub credentials come from the Keychain (Swift); after pairing Rust
//! hands new credentials back to Swift as the same JSON shape ([`StoredHub`]).

use floorlight_link::hub_client::HubTarget;
use serde::{Deserialize, Serialize};

use crate::qr::parse_authority;

/// The start configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartConfig {
    /// The app's private, writable directory (Application Support): device settings and
    /// conflict exports.
    pub data_dir: String,
    /// The system language (`de`, `en-US`, …); the device setting wins.
    #[serde(default)]
    pub locale: String,
    /// The device's name for the pairing form ("Felix's iPhone").
    #[serde(default)]
    pub device_name: String,
    /// Start in the offline demo (no hub; ADR 0071).
    #[serde(default)]
    pub demo: bool,
    /// The time zone's offset from UTC in seconds at start (`TimeZone.current`), for the
    /// kiosk's night window (`Host::local_day_ms`).
    #[serde(default)]
    pub utc_offset_s: i32,
    /// The paired hub from the Keychain, if any.
    #[serde(default)]
    pub hub: Option<StoredHub>,
    /// The Home Assistant login for the hub through ingress (ADR 0072), if any.
    #[serde(default)]
    pub remote: Option<StoredRemote>,
}

/// Everything the Keychain keeps for floorlight, as one JSON object (the `save_credentials`
/// callback writes it, the start configuration carries its fields).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<StoredHub>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<StoredRemote>,
}

impl Credentials {
    pub fn to_json(&self) -> String {
        // a struct of strings always serializes
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// The Home Assistant login of the ingress route (ADR 0072).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredRemote {
    /// HA's base URL (`https://ha.example.org`).
    pub ha_url: String,
    /// HA's refresh token for this device (a secret: never logged).
    pub refresh_token: String,
    /// The add-on's slug once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// This device's id towards the hub's profiles, 32 hex digits.
    pub device: String,
}

impl StoredRemote {
    /// The link's ingress route.
    ///
    /// # Errors
    /// A bad URL, an empty token or a device id that is not 32 hex digits.
    pub fn route(
        &self,
        agent: &str,
    ) -> Result<floorlight_link::hub_client::IngressRoute, ConfigError> {
        let ha_url = floorlight_link::ingress::base_url(&self.ha_url)
            .map_err(|_| ConfigError::BadHub("Home Assistant URL"))?;
        if self.refresh_token.trim().is_empty() {
            return Err(ConfigError::BadHub("Home Assistant login"));
        }
        let device = parse_hex16(&self.device).ok_or(ConfigError::BadHub("device id"))?;
        Ok(floorlight_link::hub_client::IngressRoute {
            ha_url,
            refresh_token: self.refresh_token.clone(),
            slug: self.slug.clone(),
            ca_pem: None,
            device,
            agent: agent.to_owned(),
        })
    }
}

/// 16 bytes from 32 hex digits.
pub fn parse_hex16(s: &str) -> Option<[u8; 16]> {
    let s = s.trim();
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A paired hub as the Keychain keeps it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredHub {
    /// `host:port`.
    pub address: String,
    /// The device token (a secret: never logged).
    pub token: String,
    /// The pinned certificate's SHA-256, as hex (ADR 0037).
    pub fingerprint: String,
}

/// A [`StoredHub`] that parsed.
#[derive(Clone, PartialEq, Eq)]
pub struct HubCredentials {
    pub target: HubTarget,
    pub token: String,
    pub fingerprint: [u8; 32],
}

/// Why the configuration was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    Json(String),
    NoDataDir,
    BadHub(&'static str),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(e) => write!(f, "bad start configuration: {e}"),
            Self::NoDataDir => f.write_str("the start configuration has no data_dir"),
            Self::BadHub(what) => write!(f, "the stored hub has a bad {what}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl StartConfig {
    /// Parses and checks the JSON from Swift.
    ///
    /// # Errors
    /// Malformed JSON, unknown fields or an empty `data_dir`.
    pub fn parse(json: &str) -> Result<Self, ConfigError> {
        let c: Self = serde_json::from_str(json).map_err(|e| ConfigError::Json(e.to_string()))?;
        if c.data_dir.trim().is_empty() {
            return Err(ConfigError::NoDataDir);
        }
        Ok(c)
    }

    /// The UI language: `de` for a German locale, else `en`.
    pub fn language(&self) -> &'static str {
        floorlight_ui::language_from_locale(&self.locale)
    }
}

impl StoredHub {
    /// The credentials, checked.
    ///
    /// # Errors
    /// A bad address, an empty token or a fingerprint that is not 64 hex digits.
    pub fn credentials(&self) -> Result<HubCredentials, ConfigError> {
        let target = parse_authority(&self.address).ok_or(ConfigError::BadHub("address"))?;
        if self.token.trim().is_empty() {
            return Err(ConfigError::BadHub("token"));
        }
        let fingerprint = floorlight_hub::pairing::parse_fingerprint(&self.fingerprint)
            .ok_or(ConfigError::BadHub("fingerprint"))?;
        Ok(HubCredentials {
            target,
            token: self.token.clone(),
            fingerprint,
        })
    }
}

impl HubCredentials {
    /// The Keychain form.
    pub fn stored(&self) -> StoredHub {
        StoredHub {
            address: self.target.address(),
            token: self.token.clone(),
            fingerprint: hex(&self.fingerprint),
        }
    }

    /// The Keychain form as JSON.
    pub fn to_json(&self) -> String {
        // a struct of strings always serializes
        serde_json::to_string(&self.stored()).unwrap_or_default()
    }
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

// Secrets never reach a log through `{:?}` (review phase-13 nit).
impl std::fmt::Debug for StoredRemote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredRemote")
            .field("ha_url", &self.ha_url)
            .field("refresh_token", &"<redacted>")
            .field("slug", &self.slug)
            .field("device", &self.device)
            .finish()
    }
}

impl std::fmt::Debug for StoredHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredHub")
            .field("address", &self.address)
            .field("token", &"<redacted>")
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl std::fmt::Debug for HubCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubCredentials")
            .field("target", &self.target)
            .field("token", &"<redacted>")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn debug_output_hides_the_secrets() {
        let cfg = super::StartConfig::parse(
            r#"{"data_dir":"/x","hub":{"address":"h:1","token":"tok-secret","fingerprint":"00"},
                "remote":{"ha_url":"https://h","refresh_token":"rt-secret","device":"00"}}"#,
        )
        .unwrap();
        let text = format!("{cfg:?}");
        assert!(
            !text.contains("tok-secret") && !text.contains("rt-secret"),
            "{text}"
        );
        assert!(text.contains("<redacted>"));
    }

    use super::*;

    #[test]
    fn minimal_config_and_defaults() {
        let c = StartConfig::parse(r#"{"data_dir":"/var/app"}"#).unwrap();
        assert_eq!(c.data_dir, "/var/app");
        assert!(!c.demo && c.hub.is_none());
        assert_eq!(c.language(), "en");
        let c = StartConfig::parse(r#"{"data_dir":"/d","locale":"de-AT","demo":true}"#).unwrap();
        assert_eq!(c.language(), "de");
        assert!(c.demo);
    }

    #[test]
    fn bad_configs_are_refused() {
        assert!(matches!(StartConfig::parse("{"), Err(ConfigError::Json(_))));
        assert!(matches!(
            StartConfig::parse(r#"{"data_dir":"/d","colour":"red"}"#),
            Err(ConfigError::Json(_))
        ));
        assert_eq!(
            StartConfig::parse(r#"{"data_dir":"  "}"#),
            Err(ConfigError::NoDataDir)
        );
    }

    #[test]
    fn stored_hub_round_trips_through_json() {
        let creds = HubCredentials {
            target: HubTarget {
                host: "fd00::5".into(),
                port: 7420,
            },
            token: "secret".into(),
            fingerprint: [0x5a; 32],
        };
        let json = creds.to_json();
        let back: StoredHub = serde_json::from_str(&json).unwrap();
        assert_eq!(back.address, "[fd00::5]:7420");
        assert_eq!(back.credentials().unwrap(), creds);
    }

    #[test]
    fn remote_credentials_make_an_ingress_route() {
        let r = StoredRemote {
            ha_url: "https://ha.example.org/".into(),
            refresh_token: "rt".into(),
            slug: None,
            device: "0a".repeat(16),
        };
        let route = r.route("iPhone").unwrap();
        assert_eq!(route.ha_url, "https://ha.example.org");
        assert_eq!(route.device, [0x0a; 16]);
        let mut bad = r.clone();
        bad.device = "xyz".into();
        assert_eq!(bad.route("x").err(), Some(ConfigError::BadHub("device id")));
        let mut bad = r;
        bad.ha_url = "ha.local".into();
        assert!(bad.route("x").is_err());
        let both = Credentials {
            hub: None,
            remote: Some(StoredRemote {
                ha_url: "http://h".into(),
                refresh_token: "t".into(),
                slug: Some("s_floorlight".into()),
                device: "00".repeat(16),
            }),
        };
        let back: Credentials = serde_json::from_str(&both.to_json()).unwrap();
        assert_eq!(back, both);
        assert!(!both.to_json().contains("\"hub\""));
        let cfg = StartConfig::parse(&format!(
            r#"{{"data_dir":"/d","remote":{}}}"#,
            serde_json::to_string(&both.remote).unwrap()
        ))
        .unwrap();
        assert!(cfg.remote.is_some());
    }

    #[test]
    fn bad_stored_hubs_are_refused() {
        let ok = StoredHub {
            address: "zima:7420".into(),
            token: "t".into(),
            fingerprint: "00".repeat(32),
        };
        assert!(ok.credentials().is_ok());
        let mut b = ok.clone();
        b.address = "zima:port".into();
        assert_eq!(b.credentials(), Err(ConfigError::BadHub("address")));
        let mut b = ok.clone();
        b.token = " ".into();
        assert_eq!(b.credentials(), Err(ConfigError::BadHub("token")));
        let mut b = ok;
        b.fingerprint = "00".into();
        assert_eq!(b.credentials(), Err(ConfigError::BadHub("fingerprint")));
    }
}
