// SPDX-License-Identifier: LicenseRef-Proprietary

use console_kernel_core::{EffectivePeriod, KernelError};
use time::{Date, macros::date};

use crate::{Instrument, statutory_instruments_retrieved_on};

const ANNEX_TITLE: &str = "소득세법 시행령 별표 2 (근로소득 간이세액표)";

/// Source versions selected by the withholding date. Supplementary Article 15 of
/// Decree 36129 applies the February 27 Annex revision from March 1.
#[must_use]
pub fn simplified_withholding_table_instruments() -> Vec<(EffectivePeriod, Instrument)> {
    vec![
        (
            EffectivePeriod::new(date!(2026 - 01 - 01), Some(date!(2026 - 01 - 02))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 주3 (2024. 2. 29. 개정) — 공제대상 자녀 1명 12,500원, 2명 29,160원, 2명 초과 시 1명당 25,000원 추가",
                promulgation_ko: "대통령령 제36000호",
                enforced_on: date!(2026 - 01 - 01),
                url: "https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=282539&efYd=20260101",
                retrieved_on: date!(2026 - 11 - 29),
            },
        ),
        (
            EffectivePeriod::new(date!(2026 - 01 - 02), Some(date!(2026 - 03 - 01))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 — 별표시행일자 2026-01-02, 별표HWP파일명 law0039562025123035947KC_000200E_20260102.hwp (주3 자녀세액공제 1명 12,500원)",
                promulgation_ko: "대통령령 제35947호",
                enforced_on: date!(2026 - 01 - 02),
                url: "https://www.law.go.kr/법령/소득세법시행령",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        ),
        (
            EffectivePeriod::new(date!(2026 - 03 - 01), Some(date!(2026 - 04 - 23))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 및 부칙 제15조 — 2026-03-01 이후 원천징수분부터 적용, 별표HWP파일명 law0039562026022736129KC_000200E_20260227.hwp (주3 자녀세액공제 1명 20,830원)",
                promulgation_ko: "대통령령 제36129호",
                enforced_on: date!(2026 - 02 - 27),
                url: "https://www.law.go.kr/lsRvsDocListP.do?lsId=003956",
                retrieved_on: date!(2026 - 11 - 29),
            },
        ),
        (
            EffectivePeriod::new(date!(2026 - 04 - 23), Some(date!(2026 - 07 - 01))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 (근로소득 간이세액표, 제189조제1항 관련) — 별표시행일자 2026-04-23, 별표HWP파일명 law0039562026042336276KC_000200E_20260423.hwp",
                // The HWP filename carries the promulgation number:
                // `...36276KC...`. The decree in force on 2026-04-23 is
                // Presidential Decree No. 36276 (promulgated and in force the
                // same day), confirmed by eflaw. No. 36343 is enforced
                // 2026-05-22 — a month AFTER this slice begins, so it cannot be
                // what set this Annex.
                promulgation_ko: "대통령령 제36276호",
                enforced_on: date!(2026 - 04 - 23),
                url: "https://www.law.go.kr/법령/소득세법시행령",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        ),
        (
            EffectivePeriod::new(date!(2026 - 07 - 01), Some(date!(2026 - 10 - 01))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 — 별표시행일자 2026-07-01, 별표HWP파일명 law0039562026052236343KC_000200E_20260701.hwp",
                promulgation_ko: "대통령령 제36343호 (공포 2026. 5. 22.)",
                enforced_on: date!(2026 - 07 - 01),
                url: "https://www.law.go.kr/법령/소득세법시행령",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        ),
        (
            EffectivePeriod::new(date!(2026 - 10 - 01), Some(date!(2027 - 01 - 01))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 주3 (2026. 2. 27. 개정) — 공제대상 자녀 1명 20,830원, 2명 45,830원, 2명 초과 시 1명당 33,330원 추가",
                promulgation_ko: "대통령령 제36737호",
                enforced_on: date!(2026 - 10 - 01),
                url: "https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=290841&efYd=20261001",
                retrieved_on: date!(2026 - 11 - 29),
            },
        ),
        // The same Annex stays in force into 2027: no amendment effective 2027-01-01 was found.
        (
            EffectivePeriod::new(date!(2027 - 01 - 01), Some(date!(2028 - 01 - 01))),
            Instrument {
                name_ko: ANNEX_TITLE,
                article_ko: "별표 2 주3 (2026. 2. 27. 개정) — 공제대상 자녀 1명 20,830원, 2명 45,830원, 2명 초과 시 1명당 33,330원 추가",
                promulgation_ko: "대통령령 제36737호",
                enforced_on: date!(2026 - 10 - 01),
                url: "https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=290841&efYd=20261001",
                retrieved_on: date!(2026 - 12 - 11),
            },
        ),
    ]
}

pub fn withholding_table_instrument_on(day: Date) -> Result<Instrument, KernelError> {
    simplified_withholding_table_instruments()
        .into_iter()
        .find(|(period, _)| period.contains(day))
        .map(|(_, instrument)| instrument)
        .ok_or_else(|| {
            KernelError::validation(format!("missing 간이세액표 별표 version for {day}"))
        })
}
