//! Which role may send which client message (ADR 0033).

use floorlight_protocol::{ClientMsg, Role};

/// `true` if a session with `role` may send `msg`.
///
/// - viewer: `Hello`, `GetHouse`, `GetArtwork` and `GetHistory` (it receives state)
/// - controller: plus `Command`
/// - admin: everything (house edits, the entity list for the editor, settings, devices)
pub fn allowed(role: Role, msg: &ClientMsg) -> bool {
    match msg {
        ClientMsg::Hello { .. }
        | ClientMsg::GetHouse
        | ClientMsg::GetArtwork { .. }
        | ClientMsg::GetHistory { .. } => true,
        ClientMsg::Command { .. } => role >= Role::Controller,
        ClientMsg::SaveHouse { .. }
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
        | ClientMsg::SelectHouse { .. } => role == Role::Admin,
    }
}

/// A request's stable name for [`floorlight_protocol::ServerMsg::Refused`].
pub fn request_name(msg: &ClientMsg) -> &'static str {
    match msg {
        ClientMsg::Hello { .. } => "hello",
        ClientMsg::GetHouse => "get-house",
        ClientMsg::GetArtwork { .. } => "get-artwork",
        ClientMsg::GetHistory { .. } => "get-history",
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
}
