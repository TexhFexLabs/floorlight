//! The live sun (P5.2.1): azimuth and elevation from HA's location and the host clock,
//! with the "send only when it moved ≥ 1° or day/night flipped" rule applied once, on the
//! core host. Sans-io: the caller passes Unix milliseconds.

use floorlight_protocol::SunState;
use solar_positioning::time::JulianDate;
use solar_positioning::{RefractionCorrection, SolarPositions};

/// How often the core host recomputes the sun.
pub const SUN_TICK_MS: u64 = 60_000;
/// The sun is sent again once its direction moved this far.
pub const SUN_MOVE_DEG: f32 = 1.0;
/// Sunrise and sunset: the upper limb at the horizon with standard refraction.
pub const DAY_ELEVATION_DEG: f64 = -0.833;

/// Where the house stands (HA `get_config`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    pub elevation_m: f64,
}

/// Julian date (UT) of a Unix time.
fn julian_day(unix_ms: u64) -> f64 {
    unix_ms as f64 / 86_400_000.0 + 2_440_587.5
}

/// The sun's (azimuth°, elevation°) at `unix_ms`, refraction corrected for the standard
/// atmosphere (1010 hPa, 10 °C). `None` for an invalid location or time.
pub fn solar_position(loc: &Location, unix_ms: u64) -> Option<(f64, f64)> {
    let jd = julian_day(unix_ms);
    let year = 2000.0 + (jd - 2_451_545.0) / 365.25;
    let delta_t = solar_positioning::delta_t::estimate(year).ok()?;
    position_with(loc, jd, delta_t, (1010.0, 10.0))
}

fn position_with(
    loc: &Location,
    jd: f64,
    delta_t: f64,
    (pressure, temperature): (f64, f64),
) -> Option<(f64, f64)> {
    let time = JulianDate::new(jd, delta_t).ok()?;
    let refraction = RefractionCorrection::new(pressure, temperature).ok()?;
    let p = SolarPositions::new()
        .at_from_julian(
            time,
            solar_positioning::Location {
                latitude: loc.latitude,
                longitude: loc.longitude,
            },
            loc.elevation_m,
            Some(refraction),
        )
        .ok()?;
    Some((p.azimuth(), p.elevation_angle()))
}

/// The unit direction toward the sun (x east, y north, z up).
fn direction(s: &SunState) -> [f32; 3] {
    let (a, e) = (s.azimuth_deg.to_radians(), s.elevation_deg.to_radians());
    [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()]
}

/// The angle between two sun directions in degrees.
pub fn angle_deg(a: &SunState, b: &SunState) -> f32 {
    let (p, q) = (direction(a), direction(b));
    let dot = p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    dot.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Recomputes the sun and decides when clients must hear about it. No allocation.
#[derive(Clone, Debug)]
pub struct SunTracker {
    loc: Option<Location>,
    /// What the clients have: `None` = nothing sent since the last reset.
    sent: Option<Option<SunState>>,
    current: Option<SunState>,
}

impl Default for SunTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl SunTracker {
    pub fn new() -> Self {
        // without a location there is nothing to tell the clients
        Self {
            loc: None,
            sent: Some(None),
            current: None,
        }
    }

    /// A new location (HA `get_config`): the next [`Self::update`] is sent whatever the
    /// angle.
    pub fn set_location(&mut self, loc: Option<Location>) {
        self.loc = loc;
        self.sent = None;
    }

    /// Recomputes the sun. `Some(x)`: send `x` to every client.
    pub fn update(&mut self, unix_ms: u64) -> Option<Option<SunState>> {
        let now = self
            .loc
            .and_then(|l| solar_position(&l, unix_ms))
            .map(|(az, el)| SunState {
                azimuth_deg: az as f32,
                elevation_deg: el as f32,
                day: el >= DAY_ELEVATION_DEG,
            });
        self.current = now;
        let send = match (self.sent, now) {
            (None, _) => true,
            (Some(None), None) => false,
            (Some(None), Some(_)) | (Some(Some(_)), None) => true,
            // below the horizon nothing on screen follows the sun (flat night ambient, no
            // shadow pass, dark theme): only the flips matter (review I2)
            (Some(Some(old)), Some(new)) if !old.day && !new.day => false,
            (Some(Some(old)), Some(new)) => {
                new.day != old.day || angle_deg(&old, &new) >= SUN_MOVE_DEG
            }
        };
        send.then(|| {
            self.sent = Some(now);
            now
        })
    }

    /// The sun as last computed.
    pub fn current(&self) -> Option<SunState> {
        self.current
    }

    /// What the clients were last told (for a new session).
    pub fn last_sent(&self) -> Option<SunState> {
        self.sent.flatten()
    }

    /// `true` once a location is known.
    pub fn has_location(&self) -> bool {
        self.loc.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unix milliseconds of a UTC date and time (proleptic Gregorian, days from civil).
    fn utc(y: i64, m: i64, d: i64, h: i64, mi: i64, s: i64) -> u64 {
        let y2 = if m <= 2 { y - 1 } else { y };
        let era = y2.div_euclid(400);
        let yoe = y2 - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        ((days * 86_400 + h * 3600 + mi * 60 + s) * 1000) as u64
    }

    fn close(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() <= 0.1, "{what}: {got} vs {want}");
    }

    #[test]
    fn utc_helper_is_right() {
        assert_eq!(utc(1970, 1, 1, 0, 0, 0), 0);
        assert_eq!(utc(2000, 1, 1, 12, 0, 0), 946_728_000_000);
        assert_eq!(julian_day(utc(2000, 1, 1, 12, 0, 0)), 2_451_545.0);
    }

    /// The SPA paper's example (Reda & Andreas 2004, Table A5.1): 2003-10-17 12:30:30
    /// local (−7 h) = 19:30:30 UTC, 39.742476 N 105.1786 W, 1830.14 m, ΔT 67 s,
    /// 820 hPa, 11 °C → zenith 50.11162°, azimuth 194.34024°.
    #[test]
    fn matches_nrel_spa_reference() {
        let loc = Location {
            latitude: 39.742476,
            longitude: -105.1786,
            elevation_m: 1830.14,
        };
        let jd = julian_day(utc(2003, 10, 17, 19, 30, 30));
        let (az, el) = position_with(&loc, jd, 67.0, (820.0, 11.0)).unwrap();
        close(90.0 - el, 50.11162, "zenith");
        close(az, 194.34024, "azimuth");
    }

    /// Values from the NREL (now NLR) SPA calculator,
    /// `https://midcdmz.nlr.gov/solpos/spa.html` (queried 2026-11-29; midcdmz.nrel.gov no
    /// longer resolves), time zone 0, 1010 hPa, 10 °C, ΔT 69 s, refraction 0.5667:
    /// - Berlin 52.52 N 13.405 E 34 m, 2026-06-21 10:00:00 UTC → zenith 31.844016°,
    ///   azimuth 149.363389°
    /// - Sydney 33.8688 S 151.2093 E 58 m, 2026-12-21 02:00:00 UTC → zenith 10.542226°,
    ///   azimuth 351.219684°
    #[test]
    fn matches_nrel_calculator_berlin_and_sydney() {
        for (loc, t, zenith, azimuth) in [
            (
                Location {
                    latitude: 52.52,
                    longitude: 13.405,
                    elevation_m: 34.0,
                },
                utc(2026, 6, 21, 10, 0, 0),
                31.844016,
                149.363389,
            ),
            (
                Location {
                    latitude: -33.8688,
                    longitude: 151.2093,
                    elevation_m: 58.0,
                },
                utc(2026, 12, 21, 2, 0, 0),
                10.542226,
                351.219684,
            ),
        ] {
            let (az, el) = solar_position(&loc, t).unwrap();
            close(90.0 - el, zenith, "zenith");
            close(az, azimuth, "azimuth");
        }
    }

    fn berlin() -> Location {
        Location {
            latitude: 52.52,
            longitude: 13.405,
            elevation_m: 34.0,
        }
    }

    #[test]
    fn sends_only_after_one_degree() {
        let mut t = SunTracker::new();
        t.set_location(Some(berlin()));
        let start = utc(2026, 6, 21, 10, 0, 0);
        let first = t.update(start).expect("the first update is sent").unwrap();
        let mut last = first;
        let mut sent = 0;
        for k in 1..=10u64 {
            let now = start + k * SUN_TICK_MS;
            let cur = t.update(now);
            let sun = t.current().unwrap();
            match cur {
                Some(Some(s)) => {
                    assert!(angle_deg(&last, &s) >= SUN_MOVE_DEG, "sent at {k} min");
                    last = s;
                    sent += 1;
                }
                Some(None) => panic!("the sun does not vanish"),
                None => assert!(angle_deg(&last, &sun) < SUN_MOVE_DEG, "held at {k} min"),
            }
        }
        // ~0.25°/min around 10:00: a send every 4–5 minutes
        assert!((1..=3).contains(&sent), "{sent}");
    }

    /// Review focus 1: the horizon crossing is sent even below 1° of movement. (The
    /// refraction correction stops below the horizon, so the elevation steps down by
    /// about half a degree at the crossing; still less than the 1° rule.)
    #[test]
    fn day_flip_is_sent_below_one_degree() {
        // the last 10 s step before sunset in Berlin on 2026-06-21 (around 19:33 UTC)
        let day = |t| solar_position(&berlin(), t).unwrap().1 >= DAY_ELEVATION_DEG;
        let mut now = utc(2026, 6, 21, 19, 15, 0);
        while day(now + 10_000) {
            now += 10_000;
        }
        let mut t = SunTracker::new();
        t.set_location(Some(berlin()));
        let before = t.update(now).unwrap().unwrap();
        assert!(before.day);
        let after = t
            .update(now + 10_000)
            .expect("the crossing is sent")
            .unwrap();
        assert!(!after.day);
        let moved = angle_deg(&before, &after);
        assert!(moved < SUN_MOVE_DEG, "moved {moved}°");
    }

    /// Review I2: below the horizon nothing on screen depends on the sun's position, so
    /// night moves are not sent; the flip at sunset and at sunrise is.
    #[test]
    fn night_moves_are_not_sent() {
        let mut t = SunTracker::new();
        t.set_location(Some(berlin()));
        // sunset ~15:00 UTC, sunrise ~07:15 UTC the next day
        let start = utc(2026, 12, 21, 14, 0, 0);
        let mut sends = Vec::new();
        for k in 0..(20 * 60) {
            if let Some(s) = t.update(start + k * SUN_TICK_MS) {
                sends.push(s.unwrap());
            }
        }
        let night = sends.iter().filter(|s| !s.day).count();
        assert_eq!(night, 1, "only the sunset flip: {night}");
        assert!(sends.last().unwrap().day, "sunrise is sent");
    }

    #[test]
    fn new_location_resets_the_tracker() {
        let mut t = SunTracker::new();
        assert_eq!(t.update(0), None, "nothing to say without a location");
        let now = utc(2026, 6, 21, 10, 0, 0);
        t.set_location(Some(berlin()));
        assert!(t.update(now).is_some());
        assert_eq!(t.update(now), None);
        t.set_location(Some(Location {
            longitude: 13.5,
            ..berlin()
        }));
        assert!(matches!(t.update(now), Some(Some(_))), "sent despite < 1°");
        t.set_location(None);
        assert_eq!(t.update(now), Some(None));
        assert_eq!(t.update(now + SUN_TICK_MS), None, "once");
        assert_eq!(t.last_sent(), None);
    }

    #[test]
    fn invalid_location_gives_none() {
        let bad = Location {
            latitude: 91.0,
            ..berlin()
        };
        assert_eq!(solar_position(&bad, 0), None);
        let nan = Location {
            longitude: f64::NAN,
            ..berlin()
        };
        assert_eq!(solar_position(&nan, 0), None);
        let mut t = SunTracker::new();
        t.set_location(Some(bad));
        assert_eq!(t.update(0), Some(None));
    }
}
