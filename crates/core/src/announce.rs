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

use floorlight_protocol::{Alert, AlertRule, AlertSeverity, AttrValue, Command, EntityRef};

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
    /// The language code the engine speaks them in (`de-DE`, see [`voice_language`]);
    /// `None`: the engine's own default.
    pub voice: Option<Box<str>>,
}

/// The usual country of a language, for engines that list only regional variants (HA
/// Cloud has `de-AT`, `de-CH`, `de-DE`).
const USUAL_REGION: [(&str, &str); 12] = [
    ("de", "de"),
    ("en", "us"),
    ("es", "es"),
    ("fr", "fr"),
    ("it", "it"),
    ("nl", "nl"),
    ("pt", "pt"),
    ("sv", "se"),
    ("da", "dk"),
    ("nb", "no"),
    ("pl", "pl"),
    ("ja", "jp"),
];

/// The code of `supported` that speaks the language `lang` (`de`): `lang` itself, else
/// its usual country (`de-DE`), else its first variant; `None` when the engine does not
/// speak it. Without a list (HA did not answer yet) `lang` itself, as before 1.2.1.
pub fn voice_language(lang: &str, supported: Option<&[Box<str>]>) -> Option<Box<str>> {
    let Some(list) = supported else {
        return Some(lang.into());
    };
    let region_of = |code: &str| -> Option<String> {
        let (base, rest) = code.split_once(['-', '_'])?;
        base.eq_ignore_ascii_case(lang)
            .then(|| rest.to_ascii_lowercase())
    };
    let usual = USUAL_REGION
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(lang))
        .map(|(_, r)| *r);
    list.iter()
        .find(|c| c.eq_ignore_ascii_case(lang))
        .or_else(|| usual.and_then(|u| list.iter().find(|c| region_of(c).as_deref() == Some(u))))
        .or_else(|| list.iter().find(|c| region_of(c).is_some()))
        .cloned()
}

/// The language of the spoken texts: German for a German voice set on the hub, English
/// for any other voice; without one the device's language `device`.
pub fn text_language(voice: Option<&str>, device: &str) -> Box<str> {
    match voice {
        Some(v) => {
            let base = v.split(['-', '_']).next().unwrap_or(v);
            if base.eq_ignore_ascii_case("de") {
                "de".into()
            } else {
                "en".into()
            }
        }
        None => device.into(),
    }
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

/// `media_player.play_media` on `speaker` with `text` spoken by the TTS entity `engine`
/// in `language` (a code of the engine's list; `None`: the engine's default).
pub fn play_media(
    speaker: &EntityRef,
    engine: &str,
    text: &str,
    language: Option<&str>,
) -> Command {
    let mut id = format!("media-source://tts/{engine}?message={}", url_encode(text));
    if let Some(l) = language {
        id.push_str("&language=");
        id.push_str(&url_encode(l));
    }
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

/// How long a spoken alert's rule and entity are remembered after the alert ended: a
/// new alert of the same rule on the same entity within this time is not spoken again
/// unless it is more severe (review M5: an HA restart resets `last_changed`, so a window
/// open for hours comes back as a new alert after `open_min`).
pub const REANNOUNCE_AFTER_MS: u64 = 30 * 60_000;

/// A rule on an entity that was spoken.
#[derive(Debug)]
struct Spoken {
    rule: AlertRule,
    entity: EntityRef,
    /// The most severe alert spoken for it.
    severity: AlertSeverity,
    /// When an alert of it was last present.
    last_ms: u64,
}

/// Remembers which alerts were announced, so a re-evaluation never repeats one.
#[derive(Debug, Default)]
pub struct Announcer {
    /// The keys of the current list.
    seen: Vec<Box<str>>,
    spoken: Vec<Spoken>,
    primed: bool,
}

impl Announcer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the current list at `now_ms` (every evaluation, so the time an alert ended is
    /// known) and tells whether [`Announcer::on_alerts`] has anything to do: the first
    /// list, or an alert not seen before. The host resolves its listeners only then.
    pub fn note(&mut self, alerts: &[Alert], now_ms: u64) -> bool {
        // expire first: an alert back after the time is new again
        self.spoken
            .retain(|s| now_ms.saturating_sub(s.last_ms) <= REANNOUNCE_AFTER_MS);
        for s in &mut self.spoken {
            if alerts
                .iter()
                .any(|a| a.rule == s.rule && a.entity == s.entity)
            {
                s.last_ms = s.last_ms.max(now_ms);
            }
        }
        !self.primed || alerts.iter().any(|a| !self.seen.contains(&a.key))
    }

    /// The commands for the alerts of `alerts` not seen before. The first call only
    /// remembers the list: alerts that exist when the host starts are not announced again
    /// on every restart. An alert whose rule and entity were spoken in the last
    /// [`REANNOUNCE_AFTER_MS`] is spoken only if it is more severe. `text(alert, lang)`
    /// gives the spoken text; `engine` is the TTS entity (`None`: nothing is announced).
    pub fn on_alerts(
        &mut self,
        alerts: &[Alert],
        listeners: &[Listener],
        minute: u16,
        now_ms: u64,
        engine: Option<&str>,
        text: &mut dyn FnMut(&Alert, &str) -> String,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        for a in alerts {
            if self.seen.contains(&a.key) {
                continue;
            }
            let known = self
                .spoken
                .iter()
                .position(|s| s.rule == a.rule && s.entity == a.entity);
            if !self.primed {
                // present at the start: taken as spoken before
                self.remember(known, a, now_ms);
                continue;
            }
            if known.is_some_and(|i| self.spoken[i].severity >= a.severity) {
                continue;
            }
            let Some(engine) = engine else { break };
            let before = out.len();
            let mut speakers: Vec<&EntityRef> = Vec::new();
            for l in listeners {
                if a.severity < l.min
                    || l.quiet.is_some_and(|q| in_window(minute, q))
                    || speakers.contains(&&l.speaker)
                {
                    continue;
                }
                speakers.push(&l.speaker);
                out.push(play_media(
                    &l.speaker,
                    engine,
                    &text(a, &l.lang),
                    l.voice.as_deref(),
                ));
            }
            if out.len() > before {
                self.remember(known, a, now_ms);
            }
        }
        self.primed = true;
        self.seen.clear();
        self.seen.extend(alerts.iter().map(|a| a.key.clone()));
        out
    }

    fn remember(&mut self, known: Option<usize>, a: &Alert, now_ms: u64) {
        match known.and_then(|i| self.spoken.get_mut(i)) {
            Some(s) => {
                s.severity = s.severity.max(a.severity);
                s.last_ms = s.last_ms.max(now_ms);
            }
            None => self.spoken.push(Spoken {
                rule: a.rule,
                entity: a.entity.clone(),
                severity: a.severity,
                last_ms: now_ms,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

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
            voice: Some("en".into()),
        }
    }

    /// One evaluation at `minute` (also the clock: one minute = 60 s).
    fn run(a: &mut Announcer, alerts: &[Alert], ls: &[Listener], minute: u16) -> Vec<Command> {
        run_at(a, alerts, ls, minute, u64::from(minute) * 60_000)
    }

    fn run_at(
        a: &mut Announcer,
        alerts: &[Alert],
        ls: &[Listener],
        minute: u16,
        now_ms: u64,
    ) -> Vec<Command> {
        a.note(alerts, now_ms);
        a.on_alerts(
            alerts,
            ls,
            minute,
            now_ms,
            Some("tts.piper"),
            &mut |al, lang| format!("{lang}:{}", al.key),
        )
    }

    fn alert_on(key: &str, severity: AlertSeverity, rule: AlertRule, entity: &str) -> Alert {
        Alert {
            rule,
            entity: e(entity),
            ..alert(key, severity)
        }
    }

    fn primed() -> Announcer {
        let mut a = Announcer::new();
        assert!(run(&mut a, &[], &[], 0).is_empty());
        a
    }

    fn targets(cmds: &[Command]) -> Vec<&str> {
        cmds.iter().map(|c| c.target().id.as_str()).collect()
    }

    fn codes(list: &[&str]) -> Vec<Box<str>> {
        list.iter().map(|&c| c.into()).collect()
    }

    /// 1.2.1: HA Cloud speaks `de-DE`, not `de`: the device's language is matched to the
    /// engine's list, the usual country first.
    #[test]
    fn voice_language_matches_the_engines_list() {
        let cloud = codes(&[
            "de-AT", "de-CH", "de-DE", "en-AU", "en-GB", "en-US", "fr-CA",
        ]);
        assert_eq!(
            voice_language("de", Some(cloud.as_slice())).as_deref(),
            Some("de-DE")
        );
        assert_eq!(
            voice_language("en", Some(cloud.as_slice())).as_deref(),
            Some("en-US")
        );
        // no usual country in the list: the first variant
        assert_eq!(
            voice_language("fr", Some(cloud.as_slice())).as_deref(),
            Some("fr-CA")
        );
        let google = codes(&["de", "en", "en-us", "en-uk"]);
        assert_eq!(
            voice_language("de", Some(google.as_slice())).as_deref(),
            Some("de")
        );
        assert_eq!(
            voice_language("en", Some(google.as_slice())).as_deref(),
            Some("en")
        );
        let lower = codes(&["en-gb", "en-us"]);
        assert_eq!(
            voice_language("en", Some(lower.as_slice())).as_deref(),
            Some("en-us")
        );
        // the engine does not speak it: no language, HA takes the engine's own
        assert_eq!(
            voice_language("de", Some(codes(&["en-US"]).as_slice())),
            None
        );
        // the list is not known (yet): the plain code, as before
        assert_eq!(voice_language("de", None).as_deref(), Some("de"));
    }

    /// 1.2.1: a voice language set on the hub picks the text language too: German texts
    /// for a German voice, English ones for any other.
    #[test]
    fn text_language_follows_a_set_voice() {
        assert_eq!(&*text_language(Some("de-AT"), "en"), "de");
        assert_eq!(&*text_language(Some("en-GB"), "de"), "en");
        assert_eq!(&*text_language(Some("fr-FR"), "de"), "en");
        assert_eq!(&*text_language(None, "de"), "de");
    }

    /// Without a language the media id has no `language` parameter.
    #[test]
    fn play_media_without_language() {
        let Command::CallService { data, .. } =
            play_media(&e("media_player.k"), "tts.cloud", "Hi", None);
        assert_eq!(
            floorlight_protocol::attr(&data, "media_content_id"),
            Some(&AttrValue::Str(
                "media-source://tts/tts.cloud?message=Hi".into()
            ))
        );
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
        assert!(a.note(&al, 600 * 60_000));
        assert_eq!(run(&mut a, &al, &ls, 600).len(), 1);
        assert!(!a.note(&al, 601 * 60_000));
        assert!(run(&mut a, &al, &ls, 601).is_empty());
        // over, and a new episode of the same window long after
        assert!(run(&mut a, &[], &ls, 602).is_empty());
        let later = 602 * 60_000 + REANNOUNCE_AFTER_MS + 1;
        assert_eq!(
            run_at(
                &mut a,
                &[alert("w2", AlertSeverity::Warning)],
                &ls,
                700,
                later
            )
            .len(),
            1
        );
    }

    /// Review M5: an HA restart resets `last_changed`, so a window open for hours drops
    /// below `open_min` and comes back with a new key: it is not announced again.
    #[test]
    fn restart_does_not_reannounce_same_entity_rule() {
        let mut a = primed();
        let ls = [listener("media_player.kitchen", AlertSeverity::Notice)];
        assert_eq!(
            run(&mut a, &[alert("open:1", AlertSeverity::Notice)], &ls, 600).len(),
            1
        );
        // the restart: gone for 12 minutes, then back with a new `since`
        assert!(run(&mut a, &[], &ls, 601).is_empty());
        assert!(run(&mut a, &[alert("open:2", AlertSeverity::Notice)], &ls, 613).is_empty());
        // another window is a new alert
        let other = alert_on(
            "open:3",
            AlertSeverity::Notice,
            AlertRule::Open,
            "binary_sensor.door",
        );
        let both = [alert("open:2", AlertSeverity::Notice), other];
        assert_eq!(run(&mut a, &both, &ls, 614).len(), 1);
    }

    /// Review M5: a threshold that falls from critical to warning got better: no new
    /// announcement; one that rises again above what was spoken is announced.
    #[test]
    fn only_a_rising_severity_is_announced_again() {
        let mut a = primed();
        let ls = [listener("media_player.kitchen", AlertSeverity::Notice)];
        let at = |key: &str, sev| alert_on(key, sev, AlertRule::Threshold, "sensor.cpu");
        assert_eq!(
            run(&mut a, &[at("t:warn", AlertSeverity::Warning)], &ls, 600).len(),
            1
        );
        assert_eq!(
            run(&mut a, &[at("t:crit", AlertSeverity::Critical)], &ls, 601).len(),
            1
        );
        assert!(run(&mut a, &[at("t:warn2", AlertSeverity::Warning)], &ls, 602).is_empty());
        assert!(run(&mut a, &[at("t:crit2", AlertSeverity::Critical)], &ls, 603).is_empty());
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
            600 * 60_000,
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
