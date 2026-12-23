//! The words you can type for a day and a time.

use chrono::{Datelike, Days, NaiveDate, NaiveTime, Timelike};

const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// `today`, `tomorrow` (`tmw`), a weekday (`fri`), `+3` days or `2026-11-15`.
pub fn day(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    let after = |days| today.checked_add_days(Days::new(days));
    match text.as_str() {
        "today" | "tod" => return Some(today),
        "tomorrow" | "tmw" | "tmr" | "tom" => return after(1),
        _ => {}
    }
    if let Some(days) = text.strip_prefix('+') {
        return after(days.parse().ok()?);
    }
    let weekday = WEEKDAYS
        .iter()
        .position(|name| text.len() >= 3 && name.starts_with(&text));
    if let Some(weekday) = weekday {
        // The next one, a week from now if it is that day today.
        let now = today.weekday().num_days_from_monday() as usize;
        return after((weekday + 6 - now) as u64 % 7 + 1);
    }
    text.parse().ok()
}

/// 24-hour time: `9`, `9:30` or `22:00`.
fn time(text: &str) -> Option<NaiveTime> {
    let (hour, minute) = text.trim().split_once(':').unwrap_or((text.trim(), "0"));
    NaiveTime::from_hms_opt(hour.parse().ok()?, minute.parse().ok()?, 0)
}

/// Things takes 10:00 for the evening if the morning is over, and only leaves
/// 09:00, 10:00am and 12:00 alone.
fn unmistakable(time: NaiveTime) -> String {
    let suffix = if matches!(time.hour(), 10 | 11) {
        "am"
    } else {
        ""
    };
    format!("{}{suffix}", time.format("%H:%M"))
}

/// When something should happen: how Things wants it, and how to show it.
/// Words we don't know are left for Things to work out.
pub fn when(text: &str, today: NaiveDate) -> Result<(String, String), String> {
    let (name, clock) = match text.split_once('@') {
        Some((name, clock)) => (name.trim(), Some(clock)),
        None => (text.trim(), None),
    };
    let day = day(name, today);
    let lower = name.to_lowercase();
    let value = match (day, lower.as_str()) {
        (Some(day), _) if day == today => "today".into(),
        (Some(day), _) => day.to_string(),
        (None, "evening" | "eve" | "tonight") => "evening".into(),
        (None, "anytime" | "someday") if clock.is_some() => {
            return Err(format!("A time needs a day, and '{lower}' isn't one"));
        }
        (None, "anytime" | "someday") => lower,
        (None, _) => name.into(),
    };
    let label = match day {
        Some(day) if day != today => day.format("%a %-d %b").to_string(),
        _ => value.clone(),
    };
    let Some(clock) = clock else {
        return Ok((value, label));
    };
    let time = time(clock)
        .ok_or_else(|| format!("'{}' isn't a time, write it like 10:00", clock.trim()))?;
    Ok((
        format!("{value}@{}", unmistakable(time)),
        format!("{label} at {}", time.format("%H:%M")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Thursday.
    fn now() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
    }

    #[test]
    fn days_have_short_names() {
        for (text, expected) in [
            ("today", "2026-12-24"),
            ("tmw", "2026-12-25"),
            ("Tomorrow", "2026-12-25"),
            ("fri", "2026-12-25"),
            ("wed", "2026-12-30"),
            ("thu", "2026-12-31"),
            ("sunday", "2026-12-27"),
            ("+3", "2026-12-27"),
            ("2027-01-02", "2027-01-02"),
        ] {
            let day = day(text, now()).map(|d| d.to_string());
            assert_eq!(day.as_deref(), Some(expected), "{text}");
        }
        assert_eq!(day("mo", now()), None);
        assert_eq!(day("", now()), None);
    }

    #[test]
    fn times_are_24_hour_and_never_mistaken() {
        for (text, value, label) in [
            ("tmw@10:00", "2026-12-25@10:00am", "Fri 25 Dec at 10:00"),
            ("tmw@22:00", "2026-12-25@22:00", "Fri 25 Dec at 22:00"),
            ("today@9", "today@09:00", "today at 09:00"),
            ("eve @ 20:15", "evening@20:15", "evening at 20:15"),
            ("sat@0:30", "2026-12-26@00:30", "Sat 26 Dec at 00:30"),
            ("someday", "someday", "someday"),
            ("in 2 weeks", "in 2 weeks", "in 2 weeks"),
        ] {
            assert_eq!(when(text, now()), Ok((value.into(), label.into())));
        }
        for text in ["tmw@25:00", "tmw@", "tmw@ten", "someday@10:00"] {
            assert!(when(text, now()).is_err(), "{text}");
        }
    }
}
