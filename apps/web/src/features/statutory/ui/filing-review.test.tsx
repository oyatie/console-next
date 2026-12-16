// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { FilingList } from "./filing-list";

const query = vi.hoisted(() => ({ data: { items: [] as unknown[], total: 1, pending: 1, next: null }, isPending: false, isError: false, isSuccess: true, error: null, refetch: vi.fn() }));
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => query }));
vi.mock("../../../lib/react/command", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../../lib/react/command")>(),
  useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }),
}));
vi.mock("@tanstack/react-router", async () => {
  const { createElement } = await import("react");
  return { Link: ({ children }: { children: React.ReactNode }) => createElement("span", {}, children) };
});
beforeAll(() => loadCatalog("ko"));

test.each(["LEGAL_REVIEW", "PENDING"])("%s offers the filing record control", (state) => {
  query.data.items = [{
    event_id: "event-1", employee_id: "employee-1", kind: "CHANGE", insurer: "NPS", name: "홍길동",
    state, effective_date: "2026-10-24", due_date: null, due_in_days: null, deadline_status: "UNKNOWN", lifecycle_case_id: "case-1",
  }];
  const html = renderToStaticMarkup(<FilingList workplaces={query} />);
  expect(html).toContain(t("lifecycle.trail.openCase"));
  expect(html).toContain(t("statutory.record"));
});
