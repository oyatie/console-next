// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_application::{Week52Input, Week52Limits, Week52Tone, week52_tone};
use time::macros::date;
use uuid::Uuid;

#[test]
fn weekly_tone_uses_supplied_limits_at_both_boundaries() {
    let limits = Week52Limits {
        danger_hours: 50,
        warn_hours: Some(45),
    };
    for (current, projected, expected) in [
        (158400, 158400, Week52Tone::Ok),
        (158400, 162000, Week52Tone::Warn),
        (158400, 178200, Week52Tone::Warn),
        (158400, 180000, Week52Tone::Danger),
        (180000, 158400, Week52Tone::Danger),
    ] {
        let input = Week52Input {
            employee_id: Uuid::nil(),
            week_start: date!(2026 - 10 - 26),
            current_seconds: current,
            projected_seconds: projected,
            acknowledged_at: None,
        };
        assert_eq!(week52_tone(&input, limits), expected);
    }
}

#[test]
fn unknown_warning_keeps_the_statutory_danger_boundary() {
    let limits = Week52Limits {
        danger_hours: 50,
        warn_hours: None,
    };
    for (current, projected, expected) in [
        (158400, 178200, Week52Tone::Unknown),
        (158400, 180000, Week52Tone::Danger),
        (180000, 158400, Week52Tone::Danger),
        (183600, 183600, Week52Tone::Danger),
    ] {
        let input = Week52Input {
            employee_id: Uuid::nil(),
            week_start: date!(2026 - 10 - 26),
            current_seconds: current,
            projected_seconds: projected,
            acknowledged_at: None,
        };
        assert_eq!(week52_tone(&input, limits), expected);
    }
}

#[test]
fn a_second_short_of_the_limit_is_not_over_it() {
    let limits = Week52Limits {
        danger_hours: 52,
        warn_hours: Some(48),
    };
    for (seconds, expected) in [
        (48 * 3600 - 1, Week52Tone::Ok),
        (48 * 3600, Week52Tone::Warn),
        (52 * 3600 - 1, Week52Tone::Warn),
        (52 * 3600, Week52Tone::Danger),
    ] {
        let input = Week52Input {
            employee_id: Uuid::nil(),
            week_start: date!(2026 - 10 - 26),
            current_seconds: seconds,
            projected_seconds: seconds,
            acknowledged_at: None,
        };
        assert_eq!(week52_tone(&input, limits), expected, "{seconds}");
    }
}
