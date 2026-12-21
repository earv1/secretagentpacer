use chrono::{DateTime, Datelike, FixedOffset, Timelike, Utc, Weekday};

pub fn format_percent(v: Option<f64>) -> String {
    match v {
        Some(val) => format!("{}%", val.round() as i64),
        None => "—".to_string(),
    }
}

pub fn format_window_label(seconds: Option<f64>) -> String {
    let Some(s) = seconds.filter(|s| s.is_finite() && *s > 0.0) else {
        return "unknown window".to_string();
    };
    let i = s.round() as i64;
    if i % 86_400 == 0 {
        return format!("{}d", i / 86_400);
    }
    if i % 3_600 == 0 {
        return format!("{}h", i / 3_600);
    }
    format!("{}m", (i / 60).max(1))
}

/// "in 2d 3h", "in 3h 20m", "in 12m", "now", "5m ago", "2h 1m ago"
pub fn format_relative(date: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let delta = (date - now).num_milliseconds() as f64 / 1000.0;
    let a = (delta.abs() as i64) / 60;
    if a == 0 {
        return "now".to_string();
    }
    let d = a / 1440;
    let h = (a % 1440) / 60;
    let m = a % 60;
    let body = if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    };
    if delta > 0.0 {
        format!("in {body}")
    } else {
        format!("{body} ago")
    }
}

fn short_weekday(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

fn short_month(m: u32) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

/// "14:05" if same day as now, else "Thu 3 Dec 14:05" (local time zone via `local_offset_secs`).
pub fn format_clock(date: DateTime<Utc>, now: DateTime<Utc>, local_offset_secs: i32) -> String {
    let offset = FixedOffset::east_opt(local_offset_secs).unwrap_or_else(|| FixedOffset::east_opt(0).unwrap());
    let local_date = date.with_timezone(&offset);
    let local_now = now.with_timezone(&offset);
    if local_date.date_naive() == local_now.date_naive() {
        format!("{:02}:{:02}", local_date.hour(), local_date.minute())
    } else {
        format!(
            "{} {} {} {:02}:{:02}",
            short_weekday(local_date.weekday()),
            local_date.day(),
            short_month(local_date.month()),
            local_date.hour(),
            local_date.minute()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn format_percent_and_window_label() {
        assert_eq!(format_percent(None), "—");
        assert_eq!(format_percent(Some(42.6)), "43%");
        assert_eq!(format_window_label(None), "unknown window");
        assert_eq!(format_window_label(Some(604_800.0)), "7d");
        assert_eq!(format_window_label(Some(18_000.0)), "5h");
        assert_eq!(format_window_label(Some(900.0)), "15m");
    }

    #[test]
    fn format_relative_and_clock() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        assert_eq!(format_relative(now + Duration::seconds(30), now), "now");
        assert_eq!(format_relative(now + Duration::minutes(12), now), "in 12m");
        assert_eq!(format_relative(now + Duration::minutes(200), now), "in 3h 20m");
        assert_eq!(format_relative(now + Duration::hours(51), now), "in 2d 3h");
        assert_eq!(format_relative(now - Duration::minutes(5), now), "5m ago");

        assert_eq!(format_clock(now + Duration::minutes(30), now, 0), "08:30");
        assert_eq!(
            format_clock(now + Duration::days(2), now, 0),
            "Sun 17 Jan 08:00"
        );
    }
}
