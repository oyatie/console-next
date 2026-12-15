// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { failureText, LocalRefusal } from "./refusal";

beforeAll(() => loadCatalog("ko"));

test("a refusal the screen made itself shows its own words, never a connection failure", () => {
  expect(failureText(new LocalRefusal(t("entityRecord.revise.restricted")))).toBe(t("entityRecord.revise.restricted"));
  expect(failureText(new TypeError("Failed to fetch"))).toBe(t("common.networkError"));
});
