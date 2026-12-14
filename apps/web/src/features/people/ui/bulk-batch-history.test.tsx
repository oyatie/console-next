// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { BulkLifecycleBatchPage } from "../api/bulk-history";
import { BulkBatchHistory } from "./bulk-batch-history";

const state = vi.hoisted(() => ({
  data: { items: [], next_cursor: null } as BulkLifecycleBatchPage,
}));

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: state.data, isSuccess: true, isPending: false, isError: false }),
}));

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
});

test("renders empty message when no bulk appointment batches exist", () => {
  state.data = { items: [], next_cursor: null };
  const html = renderToStaticMarkup(<BulkBatchHistory />);
  expect(html).toContain(t("people.bulkHistory.empty"));
});

test("renders batch counts, statuses, and void actions according to voidability", () => {
  state.data = {
    next_cursor: null,
    items: [
      {
        batch_id: "00000000-0000-0000-0000-000000000001",
        event_type: "TRANSFER",
        effective_date: "2026-11-01",
        status: "APPLIED",
        total_count: 5,
        applied_count: 5,
        scheduled_count: 0,
        voided_count: 0,
        failed_count: 0,
        created_by_name: "Alice Kim",
        created_at: "2026-11-01T01:00:00Z",
        voidable: true,
      },
      {
        batch_id: "00000000-0000-0000-0000-000000000002",
        event_type: "PROMOTE",
        effective_date: "2026-10-01",
        status: "VOIDED",
        total_count: 2,
        applied_count: 0,
        scheduled_count: 0,
        voided_count: 2,
        failed_count: 0,
        created_by_name: "Bob Park",
        created_at: "2026-10-01T01:00:00Z",
        voidable: false,
        void_blocked_reason: "already_voided",
      },
    ],
  };

  const html = renderToStaticMarkup(<BulkBatchHistory />);
  expect(html).toContain("Alice Kim");
  expect(html).toContain("Bob Park");
  expect(html).toContain(t("people.bulkHistory.status.APPLIED"));
  expect(html).toContain(t("people.bulkHistory.status.VOIDED"));
  expect(html).toContain(t("people.bulkHistory.void"));
});
