//! Existing databases, HQ and tills already hold these exact strings, and SQL compares the
//! stored ones as text. A change here breaks shops that upgrade.

use apex_edge_clock::{Duration, Timestamp};

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap()
}

#[test]
fn stored_text_has_a_numeric_offset_and_fraction_digits_in_threes() {
    for (input, stored) in [
        ("2026-03-04T10:30:00Z", "2026-03-04T10:30:00+00:00"),
        ("2026-03-04T10:30:00.1Z", "2026-03-04T10:30:00.100+00:00"),
        (
            "2026-03-04T10:30:00.123456Z",
            "2026-03-04T10:30:00.123456+00:00",
        ),
        (
            "2026-03-04T10:30:00.1234567Z",
            "2026-03-04T10:30:00.123456700+00:00",
        ),
        ("1969-12-31T23:59:59.5Z", "1969-12-31T23:59:59.500+00:00"),
    ] {
        assert_eq!(at(input).to_rfc3339(), stored);
        assert_eq!(at(stored), at(input), "stored text reads back");
    }
}

#[test]
fn json_uses_z_and_round_trips() {
    let ts = at("2026-03-04T10:30:00.120Z");
    let json = serde_json::to_string(&ts).unwrap();
    assert_eq!(json, r#""2026-03-04T10:30:00.120Z""#);
    assert_eq!(serde_json::from_str::<Timestamp>(&json).unwrap(), ts);
    assert_eq!(
        serde_json::to_string(&at("2026-03-04T10:30:00Z")).unwrap(),
        r#""2026-03-04T10:30:00Z""#
    );
    assert!(serde_json::from_str::<Timestamp>(r#""yesterday""#).is_err());
    assert!(serde_json::from_str::<Timestamp>("5").is_err());
}

#[test]
fn other_offsets_are_converted_to_utc() {
    assert_eq!(
        at("2026-03-04T11:30:00+01:00").to_rfc3339(),
        "2026-03-04T10:30:00+00:00"
    );
}

#[test]
fn text_without_an_offset_or_with_junk_is_rejected() {
    for bad in [
        "",
        "2026-03-04",
        "2026-03-04T10:30:00",
        "2026-13-04T10:30:00Z",
        "x",
    ] {
        assert!(Timestamp::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn arithmetic_and_calendar_formatting() {
    let open = Timestamp::utc(2026, 3, 4, 8, 0, 0);
    let close = open + Duration::hours(10);
    assert_eq!(close, Timestamp::utc(2026, 3, 4, 18, 0, 0));
    assert_eq!((close - open).whole_seconds(), 36_000);
    assert_eq!((open - close).whole_seconds(), -36_000);
    assert_eq!(close - Duration::hours(10), open);
    assert_eq!(open.unix_seconds(), 1_772_611_200);
    assert_eq!(Timestamp::UNIX_EPOCH.unix_seconds(), 0);
    assert_eq!(open.date_time(), "2026-03-04T08:00:00");
    assert_eq!(open.date(), "2026-03-04");
}

#[test]
fn text_an_hq_may_send_is_accepted() {
    for (input, stored) in [
        // "Never expires" on promotions and coupons.
        ("9999-12-31T23:59:59Z", "9999-12-31T23:59:59+00:00"),
        (
            "9999-12-31T23:59:59.9999999Z",
            "9999-12-31T23:59:59.999999900+00:00",
        ),
        (
            "2026-03-04T10:30:00.1234567891Z",
            "2026-03-04T10:30:00.123456789+00:00",
        ),
        ("2026-03-04T10:30:00+0100", "2026-03-04T09:30:00+00:00"),
        ("2026-03-04 10:30:00Z", "2026-03-04T10:30:00+00:00"),
    ] {
        assert_eq!(at(input).to_rfc3339(), stored, "{input}");
    }
}

#[test]
fn dates_past_the_supported_range_never_panic() {
    assert!(Timestamp::parse("9999-12-31T23:59:59-10:00").is_err());
    assert!(Timestamp::parse("0000-01-01T00:00:00+10:00").is_ok());
    let last = at("9999-12-31T23:59:59Z");
    assert_eq!((last + Duration::days(1)).date(), "9999-12-31");
    let far = Timestamp::now() + Duration::seconds(i64::MAX);
    assert_eq!(far.date(), "9999-12-31");
}
