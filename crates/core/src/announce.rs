//! Alert announcements through Home Assistant (P10.6.5, design §4.5 item 6, ADR 0054).
//!
//! The core host announces: for every **new** alert it collects the devices that want it
//! (mode `announce`, severity at least their minimum, outside their quiet hours), takes
//! each device's speaker, and calls `media_player.play_media` with an HA TTS media source
//! **once per speaker**, however many devices share it. Devices may be offline: the alert
//! concerns the house. No chime, `announce: true` so music ducks and resumes.
//!
//! Sans-io: the host resolves speakers, the TTS engine and the texts and sends the
//! commands.

use floorlight_protocol::{Alert, AlertSeverity, AttrValue, Command, EntityRef};

/// One device that wants announcements, with everything resolved by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct Listener {
    pub speaker: EntityRef,
    /// The least severe alert it wants to hear.
    pub min: AlertSeverity,
    /// Quiet hours as minutes after local midnight `(start, end)`; may wrap midnight.
    pub quiet: Option<(u16, u16)>,
    /// The language of its texts (`de`, `en`).
    pub lang: Box<str>,
}

/// Whether `minute` (after local midnight) lies in the window `(start, end)`; a window
/// over midnight wraps. An empty window (`start == end`) is never quiet.
pub fn in_window(minute: u16, (start, end): (u16, u16)) -> bool {
    match start.cmp(&end) {
        std::cmp::Ordering::Less => (start..end).contains(&minute),
        std::cmp::Ordering::Greater => minute >= start || minute < end,
        std::cmp::Ordering::Equal => false,
    }
}

/// Percent-encodes `s` for a URL query value (RFC 3986 unreserved characters stay).
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            // no temporary `String` per byte (review N3)
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
    }
    out
}

/// `media_player.play_media` on `speaker` with `text` spoken by the TTS entity `engine`.
pub fn play_media(speaker: &EntityRef, engine: &str, text: &str, lang: &str) -> Command {
    let id = format!(
        "media-source://tts/{engine}?message={}&language={}",
        url_encode(text),
        url_encode(lang)
    );
    // key-sorted, like every attribute list
    let data = vec![
        ("announce".into(), AttrValue::Bool(true)),
        ("media_content_id".into(), AttrValue::Str(id.into())),
        ("media_content_type".into(), AttrValue::Str("music".into())),
    ];
    Command::CallService {
        domain: "media_player".into(),
        service: "play_media".into(),
        target: speaker.clone(),
        data,
        optimistic: None,
    }
}

/// Remembers which alerts were announced, so a re-evaluation never repeats one.
#[derive(Debug, Default)]
pub struct Announcer {
    seen: Vec<Box<str>>,
    primed: bool,
}

impl Announcer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether [`Announcer::on_alerts`] has anything to do: the first list, or an alert
    /// not seen before. The host resolves its listeners only then.
    pub fn has_new(&self, alerts: &[Alert]) -> bool {
        !self.primed || alerts.iter().any(|a| !self.seen.contains(&a.key))
    }

    /// The commands for the alerts of `alerts` not seen before. The first call only
    /// remembers the list: alerts that exist when the host starts are not announced again
    /// on every restart. `text(alert, lang)` gives the spoken text; `engine` is the TTS
    /// entity (`None`: nothing is announced).
    pub fn on_alerts(
        &mut self,
        alerts: &[Alert],
        listeners: &[Listener],
        minute: u16,
        engine: Option<&str>,
        text: &mut dyn FnMut(&Alert, &str) -> String,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        if self.primed {
            for a in alerts.iter().filter(|a| !self.seen.contains(&a.key)) {
                let Some(engine) = engine else { break };
                let mut speakers: Vec<&EntityRef> = Vec::new();
                for l in listeners {
                    if a.severity < l.min
                        || l.quiet.is_some_and(|q| in_window(minute, q))
                        || speakers.contains(&&l.speaker)
                    {
                        continue;
                    }
                    speakers.push(&l.speaker);
                    out.push(play_media(&l.speaker, engine, &text(a, &l.lang), &l.lang));
                }
            }
        }
        self.primed = true;
        self.seen.clear();
        self.seen.extend(alerts.iter().map(|a| a.key.clone()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::{AlertRule, SourceId};

    fn e(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn alert(key: &str, severity: AlertSeverity) -> Alert {
        Alert {
            key: key.into(),
            severity,
            rule: AlertRule::Open,
            entity: e("binary_sensor.window"),
            object: None,
            server: None,
            since_ms: 0,
            value: None,
        }
    }

    fn listener(speaker: &str, min: AlertSeverity) -> Listener {
        Listener {
            speaker: e(speaker),
            min,
            quiet: None,
            lang: "en".into(),
        }
    }

    fn run(a: &mut Announcer, alerts: &[Alert], ls: &[Listener], minute: u16) -> Vec<Command> {
        a.on_alerts(alerts, ls, minute, Some("tts.piper"), &mut |al, lang| {
            format!("{lang}:{}", al.key)
        })
    }

    fn primed() -> Announcer {
        let mut a = Announcer::new();
        assert!(run(&mut a, &[], &[], 0).is_empty());
        a
    }

    fn targets(cmds: &[Command]) -> Vec<&str> {
        cmds.iter().map(|c| c.target().id.as_str()).collect()
    }

    #[test]
    fn new_alert_announces_once_per_speaker() {
        let mut a = primed();
        let ls = [
            listener("media_player.kitchen", AlertSeverity::Notice),
            listener("media_player.kitchen", AlertSeverity::Notice),
            listener("media_player.hall", AlertSeverity::Notice),
        ];
        let cmds = run(&mut a, &[alert("w1", AlertSeverity::Warning)], &ls, 600);
        assert_eq!(
            targets(&cmds),
            ["media_player.kitchen", "media_player.hall"]
        );
        let Command::CallService {
            domain,
            service,
            data,
            ..
        } = &cmds[0];
        assert_eq!((&**domain, &**service), ("media_player", "play_media"));
        assert_eq!(
            floorlight_protocol::attr(data, "media_content_id"),
            Some(&AttrValue::Str(
                "media-source://tts/tts.piper?message=en%3Aw1&language=en".into()
            ))
        );
        assert_eq!(
            floorlight_protocol::attr(data, "announce"),
            Some(&AttrValue::Bool(true))
        );
    }

    #[test]
    fn same_alert_is_not_repeated_on_reevaluation() {
        let mut a = primed();
        let ls = [listener("media_player.kitchen", AlertSeverity::Notice)];
        let al = [alert("w1", AlertSeverity::Warning)];
        assert!(a.has_new(&al));
        assert_eq!(run(&mut a, &al, &ls, 600).len(), 1);
        assert!(!a.has_new(&al));
        assert!(run(&mut a, &al, &ls, 601).is_empty());
        // a new episode has a new key
        assert_eq!(
            run(&mut a, &[alert("w2", AlertSeverity::Warning)], &ls, 602).len(),
            1
        );
    }

    #[test]
    fn alerts_present_at_start_are_not_announced() {
        let mut a = Announcer::new();
        let ls = [listener("media_player.kitchen", AlertSeverity::Notice)];
        assert!(run(&mut a, &[alert("old", AlertSeverity::Critical)], &ls, 600).is_empty());
    }

    #[test]
    fn below_min_severity_suppresses() {
        let mut a = primed();
        let ls = [listener("media_player.kitchen", AlertSeverity::Critical)];
        assert!(run(&mut a, &[alert("w1", AlertSeverity::Warning)], &ls, 600).is_empty());
    }

    #[test]
    fn quiet_hours_suppress() {
        let mut a = primed();
        let mut l = listener("media_player.kitchen", AlertSeverity::Notice);
        l.quiet = Some((22 * 60, 6 * 60));
        let al = [alert("w1", AlertSeverity::Warning)];
        assert!(run(&mut a, &al, &[l.clone()], 23 * 60).is_empty());
        assert!(
            run(
                &mut a,
                &[alert("w2", AlertSeverity::Warning)],
                &[l],
                12 * 60
            )
            .len()
                == 1
        );
    }

    #[test]
    fn no_tts_engine_no_call() {
        let mut a = primed();
        let ls = [listener("media_player.kitchen", AlertSeverity::Notice)];
        let cmds = a.on_alerts(
            &[alert("w1", AlertSeverity::Warning)],
            &ls,
            600,
            None,
            &mut |_, _| String::new(),
        );
        assert!(cmds.is_empty());
    }

    #[test]
    fn windows_wrap_midnight() {
        assert!(in_window(30, (23 * 60, 60)));
        assert!(!in_window(120, (23 * 60, 60)));
        assert!(in_window(600, (480, 720)));
        assert!(!in_window(600, (600, 600)));
    }

    #[test]
    fn text_is_url_encoded() {
        assert_eq!(url_encode("Bad offen: 10 min"), "Bad%20offen%3A%2010%20min");
        assert_eq!(url_encode("Küche"), "K%C3%BCche");
    }
}
