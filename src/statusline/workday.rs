//! # Workday Countdown Architecture
//!
//! Counts how many more days a rate limit window can be worked with before it
//! resets.
//!
//! ## Core Design
//!
//! Hours spent asleep are worth nothing, so the count is not a rounding of the
//! time left: 2 days 2 hours is three days in the early afternoon, while
//! 2 days 8 hours is two days late in the evening. What matters is where now
//! and the reset fall relative to the working hours.
//!
//! ## Flow
//!
//! 1. **Enumerate**: take each local calendar date from today to the reset's.
//! 2. **Measure**: intersect that date's working hours with the time between
//!    now and the reset.
//! 3. **Count**: a date counts when at least half of its working hours remain.
//!
//! ## Edge Cases
//!
//! Weekends count like any other day. Both ends of the working hours are
//! resolved in the local time zone, so a DST change shortens or lengthens that
//! date's hours.
//!
//! The clocks going back can split a full day so that neither date keeps half
//! of its hours; the count never drops below one.

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use std::iter;

/// How the working hours are written in `inceptool.toml`.
const TIME_FORMAT: &str = "%H:%M";

/// Why a pair of times is not a workday.
#[derive(Debug, thiserror::Error)]
pub enum WorkdayError {
    /// One of the two is not a time of day.
    #[error("expected a time of day as HH:MM")]
    Time(#[from] jiff::Error),
    /// The hours are empty or wrap past midnight.
    #[error("the workday must start before it ends")]
    Order,
}

/// The hours of a day spent working, in local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Workday {
    start: Time,
    end: Time,
}

/// Where and when the days until a reset are counted.
#[derive(Debug, Clone)]
pub struct Calendar {
    zone: TimeZone,
    workday: Workday,
}

impl Calendar {
    /// Counts days of `workday` hours in `zone`.
    #[must_use = "returns the calendar; has no side effects"]
    pub const fn new(zone: TimeZone, workday: Workday) -> Self {
        Self { zone, workday }
    }

    /// Returns [`Workday::days_left`] for two moments in Unix epoch seconds, or
    /// `None` if either is outside the supported range of dates.
    #[must_use = "returns the number of days; has no side effects"]
    pub fn days_left(&self, now: u64, reset: u64) -> Option<u64> {
        let at = |secs: u64| Timestamp::from_second(i64::try_from(secs).ok()?).ok();

        Some(self.workday.days_left(at(now)?, at(reset)?, &self.zone))
    }
}

impl Workday {
    /// The hours assumed when no configuration sets them.
    pub const DEFAULT: Self = Self {
        start: Time::constant(9, 0, 0, 0),
        end: Time::constant(19, 0, 0, 0),
    };

    /// Returns the hours from `start` to `end`.
    ///
    /// # Errors
    ///
    /// Returns [`WorkdayError::Order`] unless `start` is before `end`.
    pub fn new(start: Time, end: Time) -> Result<Self, WorkdayError> {
        if start < end {
            Ok(Self { start, end })
        } else {
            Err(WorkdayError::Order)
        }
    }

    /// Returns the hours between two times written as `HH:MM`.
    ///
    /// # Errors
    ///
    /// Returns [`WorkdayError`] if either is not a time of day, or `start` is
    /// not before `end`.
    pub fn parse(start: &str, end: &str) -> Result<Self, WorkdayError> {
        Self::new(
            Time::strptime(TIME_FORMAT, start)?,
            Time::strptime(TIME_FORMAT, end)?,
        )
    }

    /// Returns the start and the end as [`Workday::parse`] reads them.
    #[must_use = "returns the formatted times; has no side effects"]
    pub fn written(self) -> [String; 2] {
        [self.start, self.end].map(|time| time.strftime(TIME_FORMAT).to_string())
    }

    /// Returns how many dates between `now` and `reset` still offer at least
    /// half of these hours.
    #[must_use = "returns the number of days; has no side effects"]
    pub fn days_left(self, now: Timestamp, reset: Timestamp, zone: &TimeZone) -> u64 {
        let last = zone.to_datetime(reset).date();
        let dates = iter::successors(Some(zone.to_datetime(now).date()), |date| {
            date.tomorrow().ok()
        });
        let days = dates
            .take_while(|&date| date <= last)
            .filter(|&date| self.keeps_half(date, now, reset, zone))
            .count();

        u64::try_from(days).unwrap_or(u64::MAX).max(1)
    }

    /// Whether at least half of the hours on `date` lie between `now` and
    /// `reset`. A date whose hours cannot be placed in `zone` does not count.
    fn keeps_half(self, date: Date, now: Timestamp, reset: Timestamp, zone: &TimeZone) -> bool {
        let at = |time: Time| zone.to_timestamp(date.to_datetime(time));
        let (Ok(start), Ok(end)) = (at(self.start), at(self.end)) else {
            return false;
        };
        let hours = end.as_second().saturating_sub(start.as_second());
        let left = end
            .min(reset)
            .as_second()
            .saturating_sub(start.max(now).as_second());

        left.saturating_mul(2) >= hours
    }
}

impl Default for Workday {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use jiff::civil::{DateTime, date, time};
    use jiff::tz::offset;
    use rstest::rstest;

    use core::assert_matches;

    #[derive(thiserror::Error, Debug)]
    enum TestError {
        #[error(transparent)]
        Jiff(#[from] jiff::Error),
        #[error("Test failure: {0}")]
        Failure(String),
    }

    /// A moment in December 2026, when the 17th is a Thursday.
    const fn december(day: i8, hour: i8, minute: i8) -> DateTime {
        date(2026, 12, day).at(hour, minute, 0, 0)
    }

    mod parse {
        use super::*;

        #[rstest]
        #[case::office("09:00", "19:00", Workday::DEFAULT)]
        #[case::minutes(
            "08:30",
            "16:45",
            Workday { start: time(8, 30, 0, 0), end: time(16, 45, 0, 0) }
        )]
        fn accepts(
            #[case] start: &str,
            #[case] end: &str,
            #[case] expected: Workday,
        ) -> Result<(), TestError> {
            let workday = Workday::parse(start, end)
                .map_err(|error| TestError::Failure(error.to_string()))?;

            assert_eq!(workday, expected);
            Ok(())
        }

        #[rstest]
        #[case::words("morning", "19:00")]
        #[case::hour_out_of_range("09:00", "25:00")]
        #[case::empty("", "19:00")]
        fn rejects_what_is_not_a_time(#[case] start: &str, #[case] end: &str) {
            assert_matches!(Workday::parse(start, end), Err(WorkdayError::Time(_)));
        }

        #[rstest]
        #[case::no_hours("09:00", "09:00")]
        #[case::past_midnight("22:00", "06:00")]
        fn rejects_hours_out_of_order(#[case] start: &str, #[case] end: &str) {
            assert_matches!(Workday::parse(start, end), Err(WorkdayError::Order));
        }
    }

    mod days_left {
        use super::*;

        const OFFICE: Workday = Workday::DEFAULT;
        const EARLY: Workday = Workday {
            start: time(7, 0, 0, 0),
            end: time(15, 0, 0, 0),
        };

        /// Neither date keeps half its hours, but a whole day is left.
        #[rstest]
        fn clocks_going_back() -> Result<(), TestError> {
            let zone = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3")?;
            let now = zone.to_timestamp(date(2026, 10, 24).at(14, 1, 0, 0))?;
            let reset = zone.to_timestamp(date(2026, 10, 25).at(13, 1, 0, 0))?;

            assert_eq!(OFFICE.days_left(now, reset, &zone), 1);
            Ok(())
        }

        #[rstest]
        #[case::afternoon_with_2d_2h(OFFICE, december(17, 14, 0), december(19, 16, 0), 3)]
        #[case::afternoon_with_2d_18h(OFFICE, december(17, 14, 0), december(20, 8, 0), 3)]
        #[case::night_with_2d_8h(OFFICE, december(17, 22, 0), december(20, 6, 0), 2)]
        #[case::evening_before_a_midday_reset(OFFICE, december(17, 19, 1), december(20, 13, 0), 2)]
        #[case::half_of_today_left(OFFICE, december(17, 14, 0), december(18, 14, 0), 2)]
        #[case::under_half_of_today_left(OFFICE, december(17, 14, 1), december(18, 14, 1), 1)]
        #[case::half_of_reset_day(OFFICE, december(17, 22, 0), december(19, 14, 0), 2)]
        #[case::under_half_of_reset_day(OFFICE, december(17, 22, 0), december(19, 13, 59), 1)]
        #[case::other_hours(EARLY, december(17, 19, 1), december(20, 13, 0), 3)]
        fn counts_dates_with_half_the_hours(
            #[case] workday: Workday,
            #[case] now: DateTime,
            #[case] reset: DateTime,
            #[case] expected: u64,
        ) -> Result<(), TestError> {
            let zone = TimeZone::fixed(offset(1));
            let now = zone.to_timestamp(now)?;
            let reset = zone.to_timestamp(reset)?;

            assert_eq!(workday.days_left(now, reset, &zone), expected);
            Ok(())
        }

        /// The same two instants are a different day count in another zone.
        #[rstest]
        #[case::utc(0, 2)]
        #[case::nine_hours_behind(-9, 3)]
        fn follows_the_local_zone(
            #[case] hours: i8,
            #[case] expected: u64,
        ) -> Result<(), TestError> {
            let now: Timestamp = "2026-12-17T19:00:00Z".parse()?;
            let reset: Timestamp = "2026-12-20T13:00:00Z".parse()?;
            let zone = TimeZone::fixed(offset(hours));

            if reset <= now {
                return Err(TestError::Failure("reset must follow now".to_owned()));
            }

            assert_eq!(OFFICE.days_left(now, reset, &zone), expected);
            Ok(())
        }
    }
}
