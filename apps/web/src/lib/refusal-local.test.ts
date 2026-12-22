// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { failureText, LocalRefusal } from "./refusal";

beforeAll(() => loadCatalog("ko"));

test("a refusal the screen made itself shows its own words, never a connection failure", () => {
  expect(failureText(new LocalRefusal(t("entityRecord.revise.restricted")))).toBe(t("entityRecord.revise.restricted"));
  expect(failureText(new TypeError("Failed to fetch"))).toBe(t("common.networkError"));
});

test("a passkey-bound command refused for its passkey says to confirm with the passkey again, never the raw reason", () => {
  expect(failureText(new ApiError(401, "step_up_required", "raw upstream detail"))).toBe(t("common.failed.code.step_up_required"));
  expect(failureText(new ApiError(401, "passkey_step_up_failed", "raw upstream detail"))).toBe(t("common.failed.code.passkey_step_up_failed"));
});
