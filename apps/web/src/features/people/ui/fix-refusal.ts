// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";

/** The refusals the correction sheet words itself, each with what to do instead. */
const HIRE_REFUSAL: Partial<Record<string, MessageId>> = { pre_hire_hire_date_needs_start: "empFix.hire.preHireStart", hire_date_after_contract_end: "empFix.hire.afterContractEnd", hire_date_after_first_placement_end: "empFix.hire.afterFirstPlacementEnd", hire_date_overlaps_earlier_placement: "empFix.hire.overlapsEarlierPlacement", job_title_unknown: "empFix.catalog.unavailable" };
export const refusalText = (code: string) => { const id = HIRE_REFUSAL[code]; return id && t(id); };
