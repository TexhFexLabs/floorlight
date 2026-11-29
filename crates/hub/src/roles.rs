//! Which role may send which client message (ADR 0033).

use floorlight_protocol::{ClientMsg, Role};

/// `true` if a session with `role` may send `msg`.
///
/// - viewer: `Hello` only (it receives state)
/// - controller: plus `Command`
/// - admin: everything (house edits, the entity list for the editor, settings, devices)
pub fn allowed(role: Role, msg: &ClientMsg) -> bool {
    match msg {
        ClientMsg::Hello { .. } => true,
        ClientMsg::Command { .. } => role >= Role::Controller,
        ClientMsg::SaveHouse { .. } | ClientMsg::ListEntities { .. } => role == Role::Admin,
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
        let expect = [
            (Role::Viewer, [true, false, false, false]),
            (Role::Controller, [true, true, false, false]),
            (Role::Admin, [true, true, true, true]),
        ];
        for (role, want) in expect {
            let got = [&hello, &cmd, &save, &list].map(|m| allowed(role, m));
            assert_eq!(got, want, "{role:?}");
        }
    }
}
