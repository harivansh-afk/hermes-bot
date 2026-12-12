use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};

pub fn scheduled_time(value: &str, zone: &TimeZone) -> String {
    match value.parse::<Timestamp>() {
        Ok(time) => zone
            .to_datetime(time)
            .strftime("%b %-d, %Y · %-I:%M %p")
            .to_string(),
        Err(_) => value.to_owned(),
    }
}

pub fn separator_before(
    previous: Option<i64>,
    current: i64,
    now: i64,
    offset: i64,
) -> Option<String> {
    let zone = TimeZone::fixed(Offset::from_seconds(offset.try_into().ok()?).ok()?);
    separator_in(previous, current, now, &zone)
}

pub fn separator_in(
    previous: Option<i64>,
    current: i64,
    now: i64,
    zone: &TimeZone,
) -> Option<String> {
    let local = |seconds| {
        Timestamp::from_second(seconds)
            .ok()
            .map(|ts| zone.to_datetime(ts))
    };
    let message = local(current)?;
    if let Some(previous) = previous
        && current.abs_diff(previous) < 15 * 60
        && local(previous).is_some_and(|prev| prev.date() == message.date())
    {
        return None;
    }
    let today = local(now)?.date();
    let format = if message.date() == today {
        "%-I:%M %p"
    } else if message.date().tomorrow().ok() == Some(today) {
        "Yesterday %-I:%M %p"
    } else if message.year() == today.year() {
        "%a, %b %-d %-I:%M %p"
    } else {
        "%b %-d, %Y %-I:%M %p"
    };
    Some(message.strftime(format).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_timestamp_uses_its_own_offset() {
        let zone = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        let spring = "2026-03-08T07:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_second();
        let fall = "2026-11-01T06:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_second();
        for (at, expected) in [
            (spring - 60, "1:59 AM"),
            (spring, "3:00 AM"),
            (fall - 60, "1:59 AM"),
            (fall, "1:00 AM"),
        ] {
            assert_eq!(
                separator_in(None, at, at + 3600, &zone).as_deref(),
                Some(expected)
            );
        }
    }
}
