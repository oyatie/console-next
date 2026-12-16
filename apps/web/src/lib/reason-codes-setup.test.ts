// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { isSetupReason, reasonLabel, reasonText } from "./reason-codes";

beforeAll(() => loadCatalog("ko"));

test("the reasons the server records during setup read as words in every domain", () => {
  expect(reasonLabel("lifecycle_cancel", "SETUP_ENTRY")).toBe(t("requests.reason.SETUP_ENTRY"));
  expect(reasonLabel("role_change", "SETUP_DELETE")).toBe(t("empDoc.void.employee.reason.SETUP_DELETE"));
  // A domain with its own setup wording keeps it.
  expect(reasonLabel("settings_change", "SETUP_ENTRY")).toBe(t("reason.settings_change.SETUP_ENTRY"));
  // Free text and unknown codes pass through.
  expect(reasonLabel("lifecycle_cancel", "plan changed")).toBe("plan changed");
});

test("the server's own setup reasons are told apart from the codes a person picks", () => {
  expect(isSetupReason("SETUP_ENTRY")).toBe(true);
  expect(isSetupReason("SETUP_DELETE")).toBe(true);
  expect(isSetupReason("REORGANIZATION")).toBe(false);
  expect(isSetupReason("constructor")).toBe(false);
});

test("a free-text reason reads as typed, and the server's own setup reason in words", () => {
  expect(reasonText("SETUP_ENTRY")).toBe(t("requests.reason.SETUP_ENTRY"));
  expect(reasonText("typo in the school name")).toBe("typo in the school name");
});
