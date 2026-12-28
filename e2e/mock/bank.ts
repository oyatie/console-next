// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { mockRoute } from "./route";

/** The bank list as the server serves it, with two made-up banks. */
export const mockBankList = (page: Page) => mockRoute(page, "get", "/api/v1/ref/lists/{key}/codes", { status: 200, json: {
  list: { key: "bank", title: "Bank codes", version: "2026-12-28", status: "LOADED" },
  items: [{ code: "088", label: "Synthetic Bank" }, { code: "003", label: "Another Synthetic Bank", aliases: ["Other"] }],
} });
