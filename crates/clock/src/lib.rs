//! UTC timestamps and the two text formats ApexEdge stores and sends.
//!
//! The database keeps `2026-03-04T10:30:00.123+00:00` and compares it as text; JSON carries
//! `2026-03-04T10:30:00.123Z`. Both print the fraction with 0, 3, 6 or 9 digits.

use std::fmt;
use std::ops::{Add, Sub};

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use time::format_description::well_known::Rfc3339;
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

pub use time::Duration;

/// Text that is not a timestamp with an offset, or is one past the year 9999.
#[derive(Debug, Clone)]
pub enum ParseError {
    Invalid(time::error::Parse),
    OutOfRange,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => error.fmt(f),
            Self::OutOfRange => f.write_str("timestamp is outside the supported years"),
        }
    }
}

impl std::error::Error for ParseError {}

/// An instant in UTC, to the nanosecond, up to the end of the year 9999.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(OffsetDateTime);

impl Timestamp {
    pub const UNIX_EPOCH: Self = Self(OffsetDateTime::UNIX_EPOCH);

    pub fn now() -> Self {
        Self(OffsetDateTime::now_utc())
    }

    /// Reads RFC 3339 text in any offset. Also takes offsets without a colon (`+0100`).
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.trim();
        let parsed = OffsetDateTime::parse(text, &Rfc3339)
            .or_else(|error| match with_offset_colon(text) {
                Some(fixed) => OffsetDateTime::parse(&fixed, &Rfc3339),
                None => Err(error),
            })
            .map_err(ParseError::Invalid)?;
        parsed
            .checked_to_offset(UtcOffset::UTC)
            .map(Self)
            .ok_or(ParseError::OutOfRange)
    }

    /// A UTC calendar date and time.
    ///
    /// # Panics
    ///
    /// If there is no such date or time.
    pub fn utc(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Self {
        let date = Month::try_from(month)
            .and_then(|month| Date::from_calendar_date(year, month, day))
            .expect("a real date");
        let time = Time::from_hms(hour, minute, second).expect("a real time");
        Self(OffsetDateTime::new_utc(date, time))
    }

    /// The text stored in the database, ending in `+00:00`.
    pub fn to_rfc3339(&self) -> String {
        self.text("+00:00")
    }

    pub fn unix_seconds(&self) -> i64 {
        self.0.unix_timestamp()
    }

    /// The UTC date, as `2026-03-04`.
    pub fn date(&self) -> String {
        let t = self.0;
        format!("{:04}-{:02}-{:02}", t.year(), u8::from(t.month()), t.day())
    }

    /// The UTC date and time to the second with no offset, as `2026-03-04T10:30:00`.
    pub fn date_time(&self) -> String {
        let (hour, minute, second) = self.0.to_hms();
        format!("{}T{hour:02}:{minute:02}:{second:02}", self.date())
    }

    fn text(&self, offset: &str) -> String {
        let nanos = self.0.nanosecond();
        let fraction = if nanos == 0 {
            String::new()
        } else if nanos.is_multiple_of(1_000_000) {
            format!(".{:03}", nanos / 1_000_000)
        } else if nanos.is_multiple_of(1_000) {
            format!(".{:06}", nanos / 1_000)
        } else {
            format!(".{nanos:09}")
        };
        format!("{}{fraction}{offset}", self.date_time())
    }
}

/// `...+0100` as `...+01:00`, or `None` if the text does not end that way.
fn with_offset_colon(text: &str) -> Option<String> {
    let (rest, offset) = text.split_at_checked(text.len().checked_sub(5)?)?;
    let digits = offset.strip_prefix(['+', '-'])?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| format!("{rest}{}:{}", &offset[..3], &offset[3..]))
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text("Z"))
    }
}

/// Stops at the ends of the supported range rather than panicking.
impl Add<Duration> for Timestamp {
    type Output = Self;

    fn add(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(duration))
    }
}

impl Sub<Duration> for Timestamp {
    type Output = Self;

    fn sub(self, duration: Duration) -> Self {
        Self(self.0.saturating_sub(duration))
    }
}

impl Sub for Timestamp {
    type Output = Duration;

    fn sub(self, earlier: Self) -> Duration {
        self.0 - earlier.0
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text("Z"))
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text;
        impl de::Visitor<'_> for Text {
            type Value = Timestamp;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an RFC 3339 timestamp")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Timestamp, E> {
                Timestamp::parse(text).map_err(E::custom)
            }
        }
        deserializer.deserialize_str(Text)
    }
}
