//! W05 property tests of [`parse_import_date`], exhaustive over every day
//! from 1900-03-01 to 2099-12-31 (no sampling: 73k days × each spelling).

use time::{Date, Duration, Month};

use super::{parse_import_date, read_two_digit_year};

fn every_day() -> impl Iterator<Item = Date> {
    let first = Date::from_calendar_date(1900, Month::March, 1).unwrap();
    let last = Date::from_calendar_date(2099, Month::December, 31).unwrap();
    std::iter::successors(Some(first), move |d| d.next_day().filter(|n| *n <= last))
}

#[test]
fn every_spelling_of_every_day_reads_as_that_day() {
    let epoch = Date::from_calendar_date(1899, Month::December, 30).unwrap();
    for date in every_day() {
        let (y, m, d) = (date.year(), u8::from(date.month()), date.day());
        let serial = (date - epoch).whole_days();
        for raw in [
            format!("{y}년 {m}월 {d}일"),
            format!("{y}년{m:02}월{d:02}일"),
            format!("{y}. {m}. {d}."),
            format!("{y}.{m}.{d}"),
            format!("{y}/{m:02}/{d:02}"),
            format!("{y}{m:02}{d:02}"),
            format!("{date} 00:00:00"),
            serial.to_string(),
        ] {
            assert_eq!(parse_import_date(&raw), Some(date), "{raw}");
        }
    }
}

#[test]
fn a_day_past_the_month_end_is_never_a_date() {
    for date in every_day().filter(|d| d.next_day().is_some_and(|n| n.day() == 1)) {
        let (y, m, d) = (date.year(), u8::from(date.month()), date.day() + 1);
        for raw in [format!("{y}년 {m}월 {d}일"), format!("{y}.{m}.{d}")] {
            assert_eq!(parse_import_date(&raw), None, "{raw}");
        }
    }
}

#[test]
fn a_two_digit_year_is_never_read() {
    let first = Date::from_calendar_date(2000, Month::January, 1).unwrap();
    for n in 0..3_653 {
        let date = first + Duration::days(n);
        let (y, m, d) = (date.year() % 100, u8::from(date.month()), date.day());
        for raw in [
            format!("{y:02}년 {m}월 {d}일"),
            format!("{y:02}.{m:02}.{d:02}"),
            format!("{y:02}-{m:02}-{d:02}"),
        ] {
            assert_eq!(parse_import_date(&raw), None, "{raw}");
        }
    }
}

fn on(y: i32, m: u8, d: u8) -> Date {
    Date::from_calendar_date(y, Month::try_from(m).unwrap(), d).unwrap()
}

#[test]
fn a_two_digit_year_reads_only_inside_the_approved_window() {
    let base = on(2026, 12, 14);
    let read = |raw: &str| read_two_digit_year(raw, base);
    assert_eq!(read("98.03.02"), Some(on(1998, 3, 2)));
    assert_eq!(read("05-07-01"), Some(on(2005, 7, 1)));
    assert_eq!(read("26/12/14"), Some(on(2026, 12, 14)));
    assert_eq!(read("24. 3. 4."), Some(on(2024, 3, 4)));
    assert_eq!(read("36.12.15"), Some(on(1936, 12, 15)));
    // The same two digits are also a day within ten years after the base: four digits are asked.
    for raw in ["26.12.15", "30.01.01", "36.12.14"] {
        assert_eq!(read(raw), None, "{raw}");
    }
    // A leap day the window's year lacks is asked again, never moved.
    assert_eq!(read("23.02.29"), None);
    // The window's floor is the month's last day when the base's day is missing 100 years back.
    assert_eq!(
        read_two_digit_year("00.02.29", on(2000, 2, 29)),
        Some(on(2000, 2, 29))
    );
    // Only the separated two-digit spellings are read.
    for raw in ["2005-07-01", "240304", "05.07.01 00:00:00", "05.13.01"] {
        assert_eq!(read(raw), None, "{raw}");
    }
}

#[test]
fn every_day_of_the_window_reads_back_unless_it_could_be_a_coming_day() {
    let base = on(2026, 12, 14);
    let ten_years_on = on(2036, 12, 14);
    let first = on(1926, 12, 15);
    let days =
        std::iter::successors(Some(first), |d| d.next_day()).take_while(|d| *d <= ten_years_on);
    for date in days {
        let raw = format!(
            "{:02}.{:02}.{:02}",
            date.year() % 100,
            u8::from(date.month()),
            date.day()
        );
        let coming = Date::from_calendar_date(date.year() + 100, date.month(), date.day())
            .is_ok_and(|later| later <= ten_years_on);
        let expected = (date <= base && !coming).then_some(date);
        assert_eq!(read_two_digit_year(&raw, base), expected, "{raw}");
    }
}
