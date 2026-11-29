// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{IntervalCategory as Category, IntervalReason as Reason};
use super::{RECOGNITION_RULE_VERSION, RecognitionInterval};

impl RecognitionInterval {
    #[must_use]
    pub(super) fn new(start: u16, end: u16, category: Category, reason_code: Reason) -> Self {
        Self {
            start,
            end,
            minutes: u32::from(end - start),
            category,
            recognised: !matches!(category, Category::Break | Category::NotWork),
            reason_code,
            rule_version: RECOGNITION_RULE_VERSION,
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn holiday_intervals_preserve_work_category_and_exact_approval_boundaries() {
        use super::{Category as C, Reason as R};
        use crate::{
            records::recognise,
            schedule::{DayKind, Window},
        };
        let w = |start, end| Window { start, end };
        let r = recognise(
            &[w(1080, 1140)],
            None,
            DayKind::PublicHoliday,
            &[w(1070, 1100)],
            &[w(1090, 1120)],
            &[],
        );
        assert_eq!(
            (r.prior_approved, r.post_approved, r.excess_open),
            (20, 20, 20)
        );
        assert_eq!(
            r.intervals
                .iter()
                .map(|i| (i.start, i.end, i.category, i.reason_code))
                .collect::<Vec<_>>(),
            [
                (1080, 1100, C::Holiday, R::PriorApprovedOvertime),
                (1100, 1120, C::Holiday, R::PostApprovedOvertime),
                (1120, 1140, C::Holiday, R::HolidayWork),
            ]
        );
    }
}
