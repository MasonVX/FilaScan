// esp-hal-app 0.6.1 reports the write progress and the restart countdown as text.
pub fn percent(message: &str) -> Option<i32> {
    let (_, value) = message.trim_end().strip_suffix('%')?.rsplit_once(", ")?;
    let value = value.parse::<u8>().ok()?;
    // The last chunk may round up before the flash has been verified.
    (value <= 100).then_some(i32::from(value.min(99)))
}

pub fn restart_seconds(message: &str) -> Option<i32> {
    let (_, value) = message.trim_end().strip_suffix(" seconds")?.rsplit_once(" in ")?;
    let seconds = value.parse::<i32>().ok()?;
    (1..=5).contains(&seconds).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_reserves_100_for_success() {
        assert_eq!(percent("Downloading firmware"), None);
        assert_eq!(percent("Downloading/Flashing FilaScan version 0.3.0-beta.3\n7 secs, 67%"), Some(67));
        assert_eq!(percent("9 secs, 100%"), Some(99));
        assert_eq!(percent("9 secs, 101%"), None);
        assert_eq!(percent("9 secs, -1%"), None);
    }

    #[test]
    fn restart_reports_use_the_actual_remaining_time() {
        for seconds in 1..=5 {
            let report = format!("Firmware version FilaScan flashed successfully\nRestarting 0.3.0-beta.3 in {seconds} seconds");
            assert_eq!(restart_seconds(&report), Some(seconds));
        }
        assert_eq!(restart_seconds("Firmware flashed successfully"), None);
    }
}
