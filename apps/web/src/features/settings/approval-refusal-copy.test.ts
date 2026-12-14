// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { ApiError } from "@console/api";
import { i18n, isMessageId, loadCatalog, t } from "@console/i18n";
import { failureText } from "../../lib/refusal";

// The refusals the approval rule panels can still reach; each reads as the reader's language.
const settingsCodes = [
  "approval_policy_steps_invalid",
  "approval_policy_no_decision_step",
  "approval_policy_step_kind_invalid",
  "approval_policy_grant_required",
  "approval_policy_grant_unknown",
  "approval_policy_user_required",
  "approval_delegation_reason_too_long",
  "approval_delegation_already_revoked",
  "approval_delegation_not_found",
  "approval_delegation_not_delegator",
  "approval_delegation_no_authority",
];
const decisionCodes = ["feature_not_released", "approval_return_not_allowed", "approval_step_assigned_elsewhere", "acknowledge_sole_holder", "approval_step_undecidable"];
const hangul = /\p{Script=Hangul}/u;

for (const locale of ["ko", "en"] as const) {
  test.each(settingsCodes)("%s has settings copy in " + locale, async code => {
    await loadCatalog(locale);
    i18n.set(locale);
    try {
      const key = `settingsHub.error.${code}`;
      expect(isMessageId(key)).toBe(true);
      if (!isMessageId(key)) throw new Error(key);
      const text = t(key);
      expect(text).not.toBe(key);
      expect(hangul.test(text)).toBe(locale === "ko");
    } finally { i18n.set("ko"); }
  });

  test.each(decisionCodes)("%s has decision refusal copy in " + locale, async code => {
    await loadCatalog(locale);
    i18n.set(locale);
    try {
      const key = `common.failed.code.${code}`;
      expect(isMessageId(key)).toBe(true);
      if (!isMessageId(key)) throw new Error(key);
      const text = t(key);
      expect(hangul.test(text)).toBe(locale === "ko");
      // An unreleased feature is refused 403 like the release gate; the rest are state conflicts.
      const status = code === "feature_not_released" ? 403 : 409;
      expect(failureText(new ApiError(status, code, "internal basis", [], undefined, true))).toBe(text);
    } finally { i18n.set("ko"); }
  });
}
