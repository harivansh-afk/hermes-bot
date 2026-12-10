const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MINUTES_PER_HOUR: u32 = 60;
const MINUTES_PER_DAY: u32 = 1440;

pub fn schedule_words(schedule: &str) -> String {
    let fields: Vec<&str> = schedule.split_whitespace().collect();
    let words = match fields.as_slice() {
        [minute, hour, day, "*", weekday] => cron(minute, hour, day, weekday),
        ["every", span] => interval(span),
        _ => None,
    };
    words.unwrap_or_else(|| capitalized(schedule.trim()))
}

fn cron(minute: &str, hour: &str, day: &str, weekday: &str) -> Option<String> {
    if (day, weekday) == ("*", "*") {
        if let (Some(step), "*") = (step(minute), hour) {
            return Some(every(step, "minute"));
        }
        if let (Some(step), "0") = (step(hour), minute) {
            return Some(every(step, "hour"));
        }
        if hour == "*" {
            return match minute.parse::<u32>().ok()? {
                0 => Some("Every hour".to_owned()),
                minute => Some(format!("Every hour at :{minute:02}")),
            };
        }
    }
    let time = clock(hour.parse().ok()?, minute.parse().ok()?)?;
    match (day, weekday) {
        ("*", "*") => Some(format!("Every day at {time}")),
        ("*", "1-5") => Some(format!("Monday to Friday at {time}")),
        ("*", weekday) => {
            let weekday = weekday.parse::<usize>().ok().filter(|day| *day <= 7)?;
            Some(format!("Every {} at {time}", WEEKDAYS[weekday % 7]))
        }
        (day, "*") => {
            let day: u32 = day.parse().ok()?;
            Some(format!("Day {day} of every month at {time}"))
        }
        _ => None,
    }
}

fn interval(span: &str) -> Option<String> {
    let minutes: u32 = span.strip_suffix('m')?.parse().ok()?;
    Some(match minutes {
        0 => return None,
        minutes if minutes % MINUTES_PER_DAY == 0 => every(minutes / MINUTES_PER_DAY, "day"),
        minutes if minutes % MINUTES_PER_HOUR == 0 => every(minutes / MINUTES_PER_HOUR, "hour"),
        minutes => every(minutes, "minute"),
    })
}

fn step(field: &str) -> Option<u32> {
    field.strip_prefix("*/")?.parse().ok()
}

fn every(count: u32, unit: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("Every {count} {unit}{plural}")
}

fn clock(hour: u32, minute: u32) -> Option<String> {
    if hour > 23 || minute > 59 {
        return None;
    }
    let half = if hour < 12 { "AM" } else { "PM" };
    let hour = match hour % 12 {
        0 => 12,
        hour => hour,
    };
    Some(format!("{hour}:{minute:02} {half}"))
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}
