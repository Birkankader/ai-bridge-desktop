//! When a repeating scheduled message runs next: hourly, daily, on weekdays or weekly, in an IANA
//! time zone. Pure: no I/O and no clock, so every rule is a plain test.
//!
//! The rules (docs/features/146-recurring_scheduled_messages):
//!
//! * hourly runs follow the zone's wall clock minute;
//! * a daily, weekday or weekly run at a wall time that does not exist that day (the hour skipped
//!   when the clocks go forward) runs at the first valid time after the gap;
//! * a wall time that exists twice (the hour repeated when the clocks go back) runs once, at the
//!   first;
//! * a run that is late by more than [`Repeat::grace_ms`] is not sent (the engine records it as
//!   missed and moves on).

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How often a repeating message runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    /// Every hour at a minute (`minute`).
    Hourly,
    /// Every day at a time (`time`).
    Daily,
    /// Monday to Friday at a time (`time`).
    Weekdays,
    /// Once a week, on `weekday` at a time (`time`).
    Weekly,
}

/// The `repeat` of a scheduled message, as it is stored and as the window sends it. A key this
/// build does not know is kept in `extra`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repeat {
    pub frequency: Frequency,
    /// 0 to 59; `hourly` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minute: Option<u8>,
    /// `HH:MM` on a 24-hour clock; `daily`, `weekdays` and `weekly`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// `monday` to `sunday`; `weekly` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<String>,
    /// An IANA time zone name, such as `Europe/Istanbul`.
    pub time_zone: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

const HOUR_MS: i64 = 3_600_000;

/// The weekday names, Monday first.
const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// `HH:MM` as hour and minute.
fn parse_time(text: &str) -> Option<(i8, i8)> {
    let (hour, minute) = text.split_once(':')?;
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(hour) || !digits(minute) {
        return None;
    }
    let (hour, minute) = (hour.parse::<i8>().ok()?, minute.parse::<i8>().ok()?);
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute))
}

/// Monday = 0 … Sunday = 6.
fn weekday_index(name: &str) -> Option<usize> {
    let name = name.trim().to_ascii_lowercase();
    WEEKDAYS.iter().position(|day| *day == name)
}

impl Repeat {
    /// The fields each frequency needs are there and in range, and the time zone is one the
    /// system knows. The message names the field.
    pub fn validate(&self) -> Result<(), String> {
        match self.frequency {
            Frequency::Hourly => match self.minute {
                Some(minute) if minute < 60 => {}
                Some(_) => return Err("minute must be from 0 to 59.".into()),
                None => return Err("minute is required for an hourly repeat.".into()),
            },
            Frequency::Daily | Frequency::Weekdays | Frequency::Weekly => {
                match self.time.as_deref() {
                    Some(time) if parse_time(time).is_some() => {}
                    Some(_) => return Err("time must be HH:MM on a 24-hour clock.".into()),
                    None => return Err("time is required for this repeat.".into()),
                }
                if self.frequency == Frequency::Weekly {
                    match self.weekday.as_deref() {
                        Some(day) if weekday_index(day).is_some() => {}
                        Some(_) => {
                            return Err("weekday must be monday, tuesday, … or sunday.".into())
                        }
                        None => return Err("weekday is required for a weekly repeat.".into()),
                    }
                }
            }
        }
        if self.time_zone.trim().is_empty() {
            return Err("timeZone is required.".into());
        }
        TimeZone::get(&self.time_zone)
            .map(|_| ())
            .map_err(|_| format!("timeZone {:?} is not a known time zone.", self.time_zone))
    }

    /// How late a run may be and still be sent: half the period, at most two hours.
    pub fn grace_ms(&self) -> i64 {
        match self.frequency {
            Frequency::Hourly => HOUR_MS / 2,
            Frequency::Daily | Frequency::Weekdays | Frequency::Weekly => 2 * HOUR_MS,
        }
    }

    /// The first run strictly after `after_ms` (milliseconds since the epoch), or `None` when the
    /// repeat is not valid.
    pub fn next_after(&self, after_ms: i64) -> Option<i64> {
        self.validate().ok()?;
        let tz = TimeZone::get(&self.time_zone).ok()?;
        let after = Timestamp::from_millisecond(after_ms).ok()?;
        let local = after.to_zoned(tz.clone()).datetime();
        let mut best: Option<Timestamp> = None;
        let mut consider = |candidate: Option<Timestamp>| {
            if let Some(candidate) = candidate.filter(|candidate| *candidate > after) {
                if best.is_none_or(|best| candidate < best) {
                    best = Some(candidate);
                }
            }
        };
        match self.frequency {
            Frequency::Hourly => {
                let minute = i8::try_from(self.minute?).ok()?;
                // From two hours back, so a zone whose clock moved still finds the run just
                // after `after`; the wall clock hour is counted on the civil clock.
                let first = local
                    .date()
                    .to_datetime(Time::new(local.hour(), minute, 0, 0).ok()?)
                    .checked_sub(Span::new().hours(2))
                    .ok()?;
                for hours in 0..60_i64 {
                    let Ok(candidate) = first.checked_add(Span::new().hours(hours)) else {
                        continue;
                    };
                    // An hour that does not exist has no run: the next hour's is the next run. An
                    // hour that exists twice (the clocks went back) has a run in each of them, so
                    // the runs stay an hour apart.
                    let ambiguous = tz.to_ambiguous_timestamp(candidate);
                    if let AmbiguousOffset::Fold { .. } = ambiguous.offset() {
                        consider(ambiguous.earlier().ok());
                        consider(ambiguous.later().ok());
                    } else {
                        consider(instant_of(&tz, candidate, false));
                    }
                }
            }
            Frequency::Daily | Frequency::Weekdays | Frequency::Weekly => {
                let (hour, minute) = parse_time(self.time.as_deref()?)?;
                let time = Time::new(hour, minute, 0, 0).ok()?;
                let only_day = match self.frequency {
                    Frequency::Weekly => Some(weekday_index(self.weekday.as_deref()?)?),
                    _ => None,
                };
                let mut date: Date = local.date().yesterday().ok()?;
                for _ in 0..16 {
                    let day = usize::try_from(date.weekday().to_monday_zero_offset()).ok()?;
                    let wanted = match (self.frequency, only_day) {
                        (Frequency::Weekdays, _) => day < 5,
                        (Frequency::Weekly, Some(only)) => day == only,
                        _ => true,
                    };
                    if wanted {
                        consider(instant_of(&tz, date.to_datetime(time), true));
                    }
                    date = date.tomorrow().ok()?;
                }
            }
        }
        best.map(Timestamp::as_millisecond)
    }
}

/// The instant a wall clock time is, in `tz`. A time that exists twice is the first of them. A time
/// that does not exist is the first valid instant after the gap when `fill_gap`, else nothing.
fn instant_of(tz: &TimeZone, wall: DateTime, fill_gap: bool) -> Option<Timestamp> {
    let ambiguous = tz.to_ambiguous_timestamp(wall);
    if let AmbiguousOffset::Gap { .. } = ambiguous.offset() {
        if !fill_gap {
            return None;
        }
        // The clocks jump somewhere between the two readings the gap time could have: the
        // transition after the earlier one is the first valid instant after the gap.
        let earlier = ambiguous.earlier().ok()?;
        return tz
            .following(earlier)
            .next()
            .map(|transition| transition.timestamp())
            .or_else(|| ambiguous.compatible().ok());
    }
    ambiguous.compatible().ok()
}

/// The computer's IANA time zone, when it has a name.
pub fn system_time_zone() -> Option<String> {
    TimeZone::system().iana_name().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{iso_from_millis, millis_from_iso};

    fn at(text: &str) -> i64 {
        millis_from_iso(text).unwrap()
    }

    fn hourly(minute: u8, zone: &str) -> Repeat {
        Repeat {
            frequency: Frequency::Hourly,
            minute: Some(minute),
            time: None,
            weekday: None,
            time_zone: zone.into(),
            extra: Map::new(),
        }
    }

    fn daily(frequency: Frequency, time: &str, zone: &str) -> Repeat {
        Repeat {
            frequency,
            minute: None,
            time: Some(time.into()),
            weekday: None,
            time_zone: zone.into(),
            extra: Map::new(),
        }
    }

    fn weekly(day: &str, time: &str, zone: &str) -> Repeat {
        Repeat {
            weekday: Some(day.into()),
            ..daily(Frequency::Weekly, time, zone)
        }
    }

    fn next(repeat: &Repeat, after: &str) -> String {
        iso_from_millis(repeat.next_after(at(after)).unwrap())
    }

    #[test]
    fn hourly_runs_at_the_minute_of_the_next_hour_or_this_one() {
        let repeat = hourly(15, "UTC");
        assert_eq!(
            next(&repeat, "2026-11-05T10:10:00.000Z"),
            "2026-11-05T10:15:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T10:15:00.000Z"),
            "2026-11-05T11:15:00.000Z",
            "strictly after"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T10:40:00.000Z"),
            "2026-11-05T11:15:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-12-31T23:59:59.000Z"),
            "2027-01-01T00:15:00.000Z"
        );
    }

    #[test]
    fn hourly_follows_the_wall_clock_minute_of_a_zone_with_a_half_hour_offset() {
        // Kolkata is UTC+05:30: wall minute 10 is minute 40 of the UTC hour.
        let repeat = hourly(10, "Asia/Kolkata");
        assert_eq!(
            next(&repeat, "2026-11-05T10:00:00.000Z"),
            "2026-11-05T10:40:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T10:40:00.000Z"),
            "2026-11-05T11:40:00.000Z"
        );
    }

    #[test]
    fn daily_runs_today_when_the_time_is_ahead_and_tomorrow_when_it_has_passed() {
        // Istanbul has no daylight saving time: UTC+03:00 all year.
        let repeat = daily(Frequency::Daily, "09:00", "Europe/Istanbul");
        assert_eq!(
            next(&repeat, "2026-11-05T05:00:00.000Z"),
            "2026-11-05T06:00:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T06:00:00.000Z"),
            "2026-11-06T06:00:00.000Z",
            "strictly after"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T20:59:00.000Z"),
            "2026-11-06T06:00:00.000Z",
            "after midnight in the zone it is still the next 09:00"
        );
        assert_eq!(
            next(&repeat, "2026-12-31T10:00:00.000Z"),
            "2027-01-01T06:00:00.000Z",
            "end of year"
        );
        assert_eq!(
            next(&repeat, "2028-02-28T10:00:00.000Z"),
            "2028-02-29T06:00:00.000Z",
            "leap day"
        );
    }

    #[test]
    fn weekdays_skip_the_weekend() {
        let repeat = daily(Frequency::Weekdays, "09:00", "UTC");
        // 2026-11-06 is a Friday.
        assert_eq!(
            next(&repeat, "2026-11-06T08:00:00.000Z"),
            "2026-11-06T09:00:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-06T09:00:00.000Z"),
            "2026-11-09T09:00:00.000Z",
            "Friday to Monday"
        );
        assert_eq!(
            next(&repeat, "2026-11-07T12:00:00.000Z"),
            "2026-11-09T09:00:00.000Z",
            "Saturday to Monday"
        );
        assert_eq!(
            next(&repeat, "2026-11-08T23:00:00.000Z"),
            "2026-11-09T09:00:00.000Z",
            "Sunday to Monday"
        );
    }

    #[test]
    fn weekly_runs_on_its_day_and_wraps_to_the_next_week() {
        let repeat = weekly("wednesday", "18:30", "UTC");
        // 2026-11-04 is a Wednesday.
        assert_eq!(
            next(&repeat, "2026-11-04T18:00:00.000Z"),
            "2026-11-04T18:30:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-04T18:30:00.000Z"),
            "2026-11-11T18:30:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-05T00:00:00.000Z"),
            "2026-11-11T18:30:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-10T23:00:00.000Z"),
            "2026-11-11T18:30:00.000Z"
        );
        // The day name is read in any case.
        assert_eq!(
            next(
                &weekly("Wednesday", "18:30", "UTC"),
                "2026-11-05T00:00:00.000Z"
            ),
            "2026-11-11T18:30:00.000Z"
        );
    }

    #[test]
    fn a_daily_time_that_does_not_exist_runs_at_the_first_valid_time_after_the_gap() {
        // New York, 2026-03-08: the clocks go from 02:00 EST to 03:00 EDT. 07:00 UTC is 03:00 EDT.
        let repeat = daily(Frequency::Daily, "02:30", "America/New_York");
        assert_eq!(
            next(&repeat, "2026-03-07T12:00:00.000Z"),
            "2026-03-08T07:00:00.000Z",
            "02:30 does not exist on 8 March: 03:00 EDT"
        );
        // The day after it is 02:30 EDT again.
        assert_eq!(
            next(&repeat, "2026-03-08T12:00:00.000Z"),
            "2026-03-09T06:30:00.000Z"
        );
    }

    #[test]
    fn a_daily_time_that_exists_twice_runs_once_at_the_first() {
        // New York, 2026-11-01: 02:00 EDT goes back to 01:00 EST, so 01:30 happens twice.
        let repeat = daily(Frequency::Daily, "01:30", "America/New_York");
        assert_eq!(
            next(&repeat, "2026-10-31T12:00:00.000Z"),
            "2026-11-01T05:30:00.000Z",
            "the first 01:30 is 01:30 EDT"
        );
        // After the first one, the second 01:30 (EST, 06:30 UTC) is not a run: the next day's is.
        assert_eq!(
            next(&repeat, "2026-11-01T05:30:00.000Z"),
            "2026-11-02T06:30:00.000Z"
        );
    }

    #[test]
    fn an_hourly_run_in_the_hour_that_does_not_exist_is_left_out() {
        // New York, 2026-03-08: there is no 02:30; the runs are 01:30 EST, then 03:30 EDT.
        let repeat = hourly(30, "America/New_York");
        assert_eq!(
            next(&repeat, "2026-03-08T06:00:00.000Z"),
            "2026-03-08T06:30:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-03-08T06:30:00.000Z"),
            "2026-03-08T07:30:00.000Z"
        );
    }

    #[test]
    fn an_hourly_run_in_the_hour_that_exists_twice_runs_in_both() {
        // New York, 2026-11-01: 01:15 happens at 05:15Z (EDT) and again at 06:15Z (EST).
        let repeat = hourly(15, "America/New_York");
        assert_eq!(
            next(&repeat, "2026-11-01T04:30:00.000Z"),
            "2026-11-01T05:15:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-01T05:15:00.000Z"),
            "2026-11-01T06:15:00.000Z"
        );
        assert_eq!(
            next(&repeat, "2026-11-01T06:15:00.000Z"),
            "2026-11-01T07:15:00.000Z"
        );
    }

    #[test]
    fn the_run_after_one_is_always_later_than_it() {
        let zones = ["UTC", "Europe/Istanbul", "America/New_York", "Asia/Kolkata"];
        for zone in zones {
            for repeat in [
                hourly(5, zone),
                daily(Frequency::Daily, "09:00", zone),
                daily(Frequency::Weekdays, "23:59", zone),
                weekly("sunday", "00:00", zone),
            ] {
                let mut now = at("2026-02-25T00:00:00.000Z");
                for _ in 0..200 {
                    let run = repeat.next_after(now).unwrap();
                    assert!(run > now, "{repeat:?} after {now}");
                    now = run;
                }
            }
        }
    }

    #[test]
    fn validate_names_the_field_that_is_wrong() {
        let cases: [(Repeat, &str); 7] = [
            (hourly(10, "Not/AZone"), "timeZone"),
            (
                Repeat {
                    minute: Some(60),
                    ..hourly(0, "UTC")
                },
                "minute",
            ),
            (
                Repeat {
                    minute: None,
                    ..hourly(0, "UTC")
                },
                "minute",
            ),
            (daily(Frequency::Daily, "24:00", "UTC"), "time"),
            (daily(Frequency::Weekdays, "9:00", "UTC"), "time"),
            (
                Repeat {
                    weekday: None,
                    ..weekly("monday", "09:00", "UTC")
                },
                "weekday",
            ),
            (weekly("someday", "09:00", "UTC"), "weekday"),
        ];
        for (repeat, field) in cases {
            let error = repeat.validate().unwrap_err();
            assert!(error.contains(field), "{repeat:?}: {error}");
            assert_eq!(repeat.next_after(0), None, "{repeat:?}");
        }
        assert_eq!(hourly(59, "UTC").validate(), Ok(()));
        assert_eq!(daily(Frequency::Daily, "00:00", "UTC").validate(), Ok(()));
        assert_eq!(
            weekly("friday", "23:59", "Europe/Istanbul").validate(),
            Ok(())
        );
    }

    #[test]
    fn the_grace_is_half_the_period_and_at_most_two_hours() {
        assert_eq!(hourly(0, "UTC").grace_ms(), 30 * 60_000);
        for frequency in [Frequency::Daily, Frequency::Weekdays] {
            assert_eq!(daily(frequency, "09:00", "UTC").grace_ms(), 2 * HOUR_MS);
        }
        assert_eq!(weekly("monday", "09:00", "UTC").grace_ms(), 2 * HOUR_MS);
    }

    #[test]
    fn a_repeat_reads_and_writes_the_stored_shape_and_keeps_keys_it_does_not_know() {
        let stored = serde_json::json!({
            "frequency": "weekly", "time": "09:00", "weekday": "monday",
            "timeZone": "Europe/Istanbul", "note": 1
        });
        let repeat: Repeat = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(repeat.frequency, Frequency::Weekly);
        assert_eq!(serde_json::to_value(&repeat).unwrap(), stored);
        assert!(serde_json::from_value::<Repeat>(
            serde_json::json!({ "frequency": "cron", "timeZone": "UTC" })
        )
        .is_err());
    }

    #[test]
    fn the_system_time_zone_is_one_the_library_knows() {
        if let Some(zone) = system_time_zone() {
            assert!(TimeZone::get(&zone).is_ok(), "{zone}");
        }
    }
}
