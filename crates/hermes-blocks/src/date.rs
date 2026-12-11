const GAP_SECONDS: i64 = 15 * 60;
const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_HOUR: i64 = 3_600;
const SECONDS_PER_MINUTE: i64 = 60;
const HOURS_HALF_DAY: i64 = 12;
const DAYS_IN_WEEK: i64 = 7;
const DAYS_PER_ERA: i64 = 146_097;
const UNIX_EPOCH_SHIFT: i64 = 719_468;

const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

struct CivilDate {
    year: i64,
    month: usize,
    day: u32,
}

pub fn separator_before(
    prev_unix: Option<i64>,
    this_unix: i64,
    now_unix: i64,
    utc_offset: i64,
) -> Option<String> {
    let this_local = this_unix + utc_offset;
    let this_day = this_local.div_euclid(SECONDS_PER_DAY);
    if let Some(prev) = prev_unix {
        let prev_day = (prev + utc_offset).div_euclid(SECONDS_PER_DAY);
        if (this_unix - prev).abs() < GAP_SECONDS && this_day == prev_day {
            return None;
        }
    }

    let now_day = (now_unix + utc_offset).div_euclid(SECONDS_PER_DAY);
    let time = format_time(this_local);
    if this_day == now_day {
        return Some(time);
    }
    if this_day == now_day - 1 {
        return Some(format!("Yesterday {time}"));
    }

    let this_date = civil_from_days(this_day);
    let now_date = civil_from_days(now_day);
    let month = MONTHS[this_date.month - 1];
    if this_date.year == now_date.year {
        let weekday = WEEKDAYS[this_day.rem_euclid(DAYS_IN_WEEK) as usize];
        return Some(format!("{weekday}, {month} {} {time}", this_date.day));
    }
    Some(format!(
        "{month} {}, {} {time}",
        this_date.day, this_date.year
    ))
}

fn format_time(local_unix: i64) -> String {
    let sec = local_unix.rem_euclid(SECONDS_PER_DAY);
    let hour24 = sec / SECONDS_PER_HOUR;
    let minute = (sec % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE;
    let suffix = if hour24 >= HOURS_HALF_DAY { "PM" } else { "AM" };
    let hour12 = match hour24 % HOURS_HALF_DAY {
        0 => HOURS_HALF_DAY,
        h => h,
    };
    format!("{hour12}:{minute:02} {suffix}")
}

fn civil_from_days(days_since_epoch: i64) -> CivilDate {
    let z = days_since_epoch + UNIX_EPOCH_SHIFT;
    let era = z.div_euclid(DAYS_PER_ERA);
    let doe = z - era * DAYS_PER_ERA;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as usize;
    let year = if month <= 2 { y + 1 } else { y };
    CivilDate { year, month, day }
}
