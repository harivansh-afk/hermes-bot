use hermes_core::schedule_words;

const HERMES_DESKTOP_CASES: [(&str, &str); 14] = [
    ("0 7 * * *", "Every day at 7:00 AM"),
    ("0 7 * * 1-5", "Monday to Friday at 7:00 AM"),
    ("0 16 * * 5", "Every Friday at 4:00 PM"),
    ("0 9 15 * *", "Day 15 of every month at 9:00 AM"),
    ("0 * * * *", "Every hour"),
    ("every 2880m", "Every 2 days"),
    ("every 30m", "Every 30 minutes"),
    ("*/15 * * * *", "Every 15 minutes"),
    ("0 */2 * * *", "Every 2 hours"),
    ("15 * * * *", "Every hour at :15"),
    ("every 60m", "Every 1 hour"),
    ("30 0 * * 7", "Every Sunday at 12:30 AM"),
    ("0 12 * * *", "Every day at 12:00 PM"),
    ("5 * * * *", "Every hour at :05"),
];

const UNREADABLE: [(&str, &str); 5] = [
    ("0 9 1,15 * *", "0 9 1,15 * *"),
    ("0 9 * 6 *", "0 9 * 6 *"),
    ("61 25 * * *", "61 25 * * *"),
    ("once at 2026-02-03 14:00", "Once at 2026-02-03 14:00"),
    ("", ""),
];

#[test]
fn schedules_read_as_hermes_desktop_reads_them() {
    for (schedule, words) in HERMES_DESKTOP_CASES {
        assert_eq!(schedule_words(schedule), words, "{schedule}");
    }
}

#[test]
fn a_schedule_without_a_reading_is_shown_as_hermes_wrote_it() {
    for (schedule, words) in UNREADABLE {
        assert_eq!(schedule_words(schedule), words, "{schedule}");
    }
}
