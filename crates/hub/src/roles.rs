//! Which role may send which client message (ADR 0033).

use floorlight_protocol::{ClientMsg, Role};

/// `true` if a session with `role` may send `msg`.
///
/// - viewer: `Hello`, `GetHouse`, `GetArtwork`, `GetCameraSnapshot` and `GetHistory` (it
///   receives state)
/// - controller: plus `Command` and `TestAnnounce`
/// - admin: everything (house edits, the entity list for the editor, settings, devices)
pub fn allowed(role: Role, msg: &ClientMsg) -> bool {
    match msg {
        ClientMsg::Hello { .. }
        | ClientMsg::GetHouse
        | ClientMsg::GetArtwork { .. }
        | ClientMsg::GetCameraSnapshot { .. }
        | ClientMsg::GetAsset { .. }
        | ClientMsg::GetHistory { .. }
        | ClientMsg::GetDeviceControls { .. }
        | ClientMsg::Identify { .. }
        | ClientMsg::GetProfile { target: None }
        | ClientMsg::SetProfile { target: None, .. } => true,
        // A test announcement plays on a speaker through HA, like a command (review I1).
        ClientMsg::Command { .. } | ClientMsg::TestAnnounce => role >= Role::Controller,
        ClientMsg::SaveHouse { .. }
        | ClientMsg::PutAsset { .. }
        | ClientMsg::ListEntities { .. }
        | ClientMsg::ListDevices
        | ClientMsg::RevokeDevice { .. }
        | ClientMsg::IssueCode { .. }
        | ClientMsg::GetHubSettings
        | ClientMsg::SetHubSettings(_)
        | ClientMsg::SetHaCredentials { .. }
        | ClientMsg::SetDashboards(_)
        | ClientMsg::ImportTheme { .. }
        | ClientMsg::ExportBundle { .. }
        | ClientMsg::ImportBundle { .. }
        | ClientMsg::ListBackups
        | ClientMsg::RestoreBackup { .. }
        | ClientMsg::HaLogin { .. }
        | ClientMsg::HaLoginMfa { .. }
        | ClientMsg::HaLoginCancel
        | ClientMsg::SelectHouse { .. }
        | ClientMsg::GetProfile { target: Some(_) }
        | ClientMsg::SetProfile {
            target: Some(_), ..
        }
        | ClientMsg::SetDefaults(_)
        | ClientMsg::SetLocks { .. }
        | ClientMsg::ListProfiles
        | ClientMsg::DeviceAction { .. } => role == Role::Admin,
    }
}

/// A request's stable name for [`floorlight_protocol::ServerMsg::Refused`].
pub fn request_name(msg: &ClientMsg) -> &'static str {
    match msg {
        ClientMsg::Hello { .. } => "hello",
        ClientMsg::GetHouse => "get-house",
        ClientMsg::GetArtwork { .. } => "get-artwork",
        ClientMsg::GetCameraSnapshot { .. } => "get-camera-snapshot",
        ClientMsg::PutAsset { .. } => "put-asset",
        ClientMsg::GetAsset { .. } => "get-asset",
        ClientMsg::GetHistory { .. } => "get-history",
        ClientMsg::GetDeviceControls { .. } => "get-device-controls",
        ClientMsg::Command { .. } => "command",
        ClientMsg::SaveHouse { .. } => "save-house",
        ClientMsg::ListEntities { .. } => "list-entities",
        ClientMsg::ListDevices => "list-devices",
        ClientMsg::RevokeDevice { .. } => "revoke-device",
        ClientMsg::IssueCode { .. } => "issue-code",
        ClientMsg::GetHubSettings => "get-hub-settings",
        ClientMsg::SetHubSettings(_) => "set-hub-settings",
        ClientMsg::SetHaCredentials { .. } => "set-ha-credentials",
        ClientMsg::SetDashboards(_) => "set-dashboards",
        ClientMsg::ImportTheme { .. } => "import-theme",
        ClientMsg::ExportBundle { .. } => "export-bundle",
        ClientMsg::ImportBundle { .. } => "import-bundle",
        ClientMsg::ListBackups => "list-backups",
        ClientMsg::RestoreBackup { .. } => "restore-backup",
        ClientMsg::HaLogin { .. } => "ha-login",
        ClientMsg::HaLoginMfa { .. } => "ha-login-mfa",
        ClientMsg::HaLoginCancel => "ha-login-cancel",
        ClientMsg::SelectHouse { .. } => "select-house",
        ClientMsg::Identify { .. } => "identify",
        ClientMsg::GetProfile { .. } => "get-profile",
        ClientMsg::SetProfile { .. } => "set-profile",
        ClientMsg::SetDefaults(_) => "set-defaults",
        ClientMsg::SetLocks { .. } => "set-locks",
        ClientMsg::ListProfiles => "list-profiles",
        ClientMsg::DeviceAction { .. } => "device-action",
        ClientMsg::TestAnnounce => "test-announce",
    }
}

/// The role's name in files and on the command line.
pub fn name(role: Role) -> &'static str {
    match role {
        Role::Viewer => "viewer",
        Role::Controller => "controller",
        Role::Admin => "admin",
    }
}

/// Parses [`name`]'s output.
pub fn parse(s: &str) -> Option<Role> {
    match s {
        "viewer" => Some(Role::Viewer),
        "controller" => Some(Role::Controller),
        "admin" => Some(Role::Admin),
        _ => None,
    }
}

/// How long the HA user list stays fresh (ADR 0048).
pub const ADMIN_LIST_TTL_MS: u64 = 5 * 60_000;

/// The roles of HA users who open the add-on panel through ingress (P8.13.1, ADR 0048):
/// HA administrators are `admin`, every other HA user is `controller`. The admins come
/// from HA's user list (`config/auth/list`, cached for 5 minutes) and from the add-on
/// option `admin_users` (the fallback when the Supervisor token may not read the list).
#[derive(Debug, Default)]
pub struct IngressRoles {
    /// The `admin_users` option.
    fallback: Vec<Box<str>>,
    /// The admins of the last list, and when it arrived.
    admins: Vec<Box<str>>,
    fetched_ms: Option<u64>,
    /// When the last request was sent or refused (no new one for the TTL after a refusal).
    asked_ms: Option<u64>,
    in_flight: bool,
}

impl IngressRoles {
    pub fn new(admin_users: impl IntoIterator<Item = impl Into<Box<str>>>) -> Self {
        Self {
            fallback: admin_users.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// The role of the HA user `id`.
    pub fn role(&self, id: &str) -> Role {
        let admin = self.fallback.iter().chain(&self.admins).any(|a| &**a == id);
        if admin { Role::Admin } else { Role::Controller }
    }

    /// Whether the core host should ask HA for the user list now; marks it as asked.
    pub fn take_due(&mut self, now_ms: u64) -> bool {
        let stale =
            |t: Option<u64>| t.is_none_or(|t| now_ms.saturating_sub(t) >= ADMIN_LIST_TTL_MS);
        if self.in_flight || !stale(self.fetched_ms) || !stale(self.asked_ms) {
            return false;
        }
        self.in_flight = true;
        self.asked_ms = Some(now_ms);
        true
    }

    /// HA's answer: `(user id, admin)` pairs. Returns whether the set of admins changed
    /// (review I4: the host then re-roles the open ingress sessions).
    pub fn set_users(
        &mut self,
        users: impl IntoIterator<Item = (Box<str>, bool)>,
        now_ms: u64,
    ) -> bool {
        let mut admins: Vec<Box<str>> = users
            .into_iter()
            .filter(|(_, a)| *a)
            .map(|(id, _)| id)
            .collect();
        admins.sort_unstable();
        admins.dedup();
        let changed = admins != self.admins;
        self.admins = admins;
        self.fetched_ms = Some(now_ms);
        self.in_flight = false;
        changed
    }

    /// HA refused or failed: keep the last list (if any) and the fallback; ask again after
    /// the TTL.
    pub fn refused(&mut self, now_ms: u64) {
        self.in_flight = false;
        self.asked_ms = Some(now_ms);
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{Command, CommandId, EntityRef, SourceId};

    use super::*;

    #[test]
    fn table() {
        let cmd = ClientMsg::Command {
            id: CommandId(1),
            cmd: Command::CallService {
                domain: "light".into(),
                service: "toggle".into(),
                target: EntityRef::new(SourceId(0), "light.a"),
                data: vec![],
                optimistic: None,
            },
        };
        let save = ClientMsg::SaveHouse {
            base_revision: 1,
            doc: "".into(),
        };
        let list = ClientMsg::ListEntities { req: 1 };
        let hello = ClientMsg::Hello { version: 1 };
        let devices = ClientMsg::ListDevices;
        let revoke = ClientMsg::RevokeDevice {
            id: floorlight_protocol::DeviceId(1),
        };
        let issue = ClientMsg::IssueCode { role: Role::Admin };
        let expect = [
            (
                Role::Viewer,
                [true, false, false, false, false, false, false],
            ),
            (
                Role::Controller,
                [true, true, false, false, false, false, false],
            ),
            (Role::Admin, [true; 7]),
        ];
        for (role, want) in expect {
            let got =
                [&hello, &cmd, &save, &list, &devices, &revoke, &issue].map(|m| allowed(role, m));
            assert_eq!(got, want, "{role:?}");
        }
    }

    /// P8.G.5: every role may read a player's sound settings (changing them is a command).
    #[test]
    fn device_controls_readable_by_every_role() {
        let m = ClientMsg::GetDeviceControls {
            of: floorlight_protocol::EntityRef::new(
                floorlight_protocol::SourceId(0),
                "media_player.tv",
            ),
        };
        for role in [Role::Viewer, Role::Controller, Role::Admin] {
            assert!(allowed(role, &m), "{role:?}");
        }
    }

    /// Phase 10 (ADR 0055): every role edits its own device; other devices, the
    /// defaults, locks and device actions are admin-only.
    #[test]
    fn viewer_may_edit_only_own_profile() {
        use floorlight_protocol::{DeviceActionKind, DeviceKey, Profile};
        let other = Some(DeviceKey::Local);
        let own_set = ClientMsg::SetProfile {
            target: None,
            house: "home".into(),
            own: Profile::default(),
            base_rev: 0,
        };
        let every_role = [
            ClientMsg::Identify {
                browser: [1; 16],
                agent: "x".into(),
            },
            ClientMsg::GetProfile { target: None },
            own_set,
        ];
        let admin_only = [
            ClientMsg::GetProfile { target: other },
            ClientMsg::SetProfile {
                target: other,
                house: "home".into(),
                own: Profile::default(),
                base_rev: 0,
            },
            ClientMsg::SetDefaults(Profile::default()),
            ClientMsg::SetLocks {
                target: DeviceKey::Local,
                locks: Default::default(),
            },
            ClientMsg::ListProfiles,
            ClientMsg::DeviceAction {
                target: DeviceKey::Local,
                action: DeviceActionKind::Reload,
            },
        ];
        for role in [Role::Viewer, Role::Controller, Role::Admin] {
            for m in &every_role {
                assert!(allowed(role, m), "{role:?} {}", request_name(m));
            }
            for m in &admin_only {
                assert_eq!(
                    allowed(role, m),
                    role == Role::Admin,
                    "{role:?} {}",
                    request_name(m)
                );
            }
        }
    }

    /// Phase 10 review I1: a test announcement drives an HA service on a speaker, so it
    /// needs the controller right, like any command.
    #[test]
    fn test_announce_needs_controller() {
        assert!(!allowed(Role::Viewer, &ClientMsg::TestAnnounce));
        assert!(allowed(Role::Controller, &ClientMsg::TestAnnounce));
        assert!(allowed(Role::Admin, &ClientMsg::TestAnnounce));
    }

    /// P7.6.3: only an admin switches the served house.
    #[test]
    fn select_house_is_admin_only() {
        let m = ClientMsg::SelectHouse {
            stem: "flat".into(),
        };
        assert!(!allowed(Role::Viewer, &m));
        assert!(!allowed(Role::Controller, &m));
        assert!(allowed(Role::Admin, &m));
        assert_eq!(request_name(&m), "select-house");
    }

    #[test]
    fn names_roundtrip() {
        for r in [Role::Viewer, Role::Controller, Role::Admin] {
            assert_eq!(parse(name(r)), Some(r));
        }
        assert_eq!(parse("root"), None);
    }

    /// P8.13.1: the HA user list is fetched once and reused for 5 minutes.
    #[test]
    fn admin_list_cached() {
        let mut r = IngressRoles::default();
        assert!(r.take_due(0), "nothing fetched yet");
        assert!(!r.take_due(1), "one request at a time");
        r.set_users([("a1".into(), true), ("u2".into(), false)], 10);
        assert_eq!(r.role("a1"), Role::Admin);
        assert_eq!(r.role("u2"), Role::Controller);
        assert_eq!(r.role("unknown"), Role::Controller);
        assert!(!r.take_due(10 + ADMIN_LIST_TTL_MS - 1), "still fresh");
        assert!(r.take_due(10 + ADMIN_LIST_TTL_MS));
        // a user lost admin rights in HA
        r.set_users([("a1".into(), false)], 10 + ADMIN_LIST_TTL_MS);
        assert_eq!(r.role("a1"), Role::Controller);
    }

    /// Review I4: a new list reports whether any role changed, so the host can make open
    /// panel sessions reconnect with their new role (also when the first list arrives
    /// after an admin already opened the panel as a controller).
    #[test]
    fn set_users_reports_a_role_change() {
        let mut r = IngressRoles::default();
        assert!(
            r.set_users([("a1".into(), true), ("u2".into(), false)], 0),
            "first list"
        );
        assert!(
            !r.set_users([("u2".into(), false), ("a1".into(), true)], 1),
            "same admins"
        );
        assert!(r.set_users([("a1".into(), false)], 2), "a1 lost admin");
        assert!(!r.set_users([("u3".into(), false)], 3), "still no admin");
        let mut empty = IngressRoles::default();
        assert!(
            !empty.set_users([("u1".into(), false)], 0),
            "no admin: everyone stays controller"
        );
    }

    /// P8.13.1: when the token may not read the list, `admin_users` decides, and the list
    /// is asked for again only after the TTL.
    #[test]
    fn admin_users_fallback() {
        let mut r = IngressRoles::new(["a9"]);
        assert_eq!(r.role("a9"), Role::Admin);
        assert_eq!(r.role("u2"), Role::Controller);
        assert!(r.take_due(0));
        r.refused(5);
        assert_eq!(r.role("a9"), Role::Admin);
        assert!(!r.take_due(6), "no retry storm");
        assert!(r.take_due(5 + ADMIN_LIST_TTL_MS));
        // the list and the option add up
        r.set_users([("a1".into(), true)], 5 + ADMIN_LIST_TTL_MS);
        assert_eq!(r.role("a1"), Role::Admin);
        assert_eq!(r.role("a9"), Role::Admin);
    }
}
