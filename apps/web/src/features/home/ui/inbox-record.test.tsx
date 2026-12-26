// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import { InboxRecord } from "./inbox-record";

beforeAll(() => loadCatalog("ko"));

const facts = (message?: string) => {
  const item: AttentionInboxItem = {
    id: "leave_other_days:one", kind: "leave_other_days", lane: "turn", title: "Min Dohyeon", ref: "LV-1", urg: "wait", done: false, dueTone: "neutral",
    days_remaining: 9, can_decide: true, links: [{ kind: "my_leave", id: "one" }],
    context: { leave: { leave_type: "annual", partial_day_period: null, start_date: "2026-12-30", end_date: "2026-12-30", other_days: { asked_by: "Min Dohyeon", message, kept: false } } },
  };
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RouterContextProvider router={createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) })}>
        <InboxRecord item={item} onBack={() => {}} />
      </RouterContextProvider>
    </QueryClientProvider>,
  );
  const reason = html.split(t("home.inbox.record.reason"))[1]!.split("</dl>")[0]!;
  return reason.replaceAll(/<[^>]*>/g, "|").split("|").filter(Boolean);
};

test("what an approver wrote stands in the reason, under the days it is about", () => {
  const days = `${t("leave.type.annual")} · ${fmtDateShortWeekday("2026-12-30")}`;
  expect(facts("The line is short")).toEqual([days, "Min Dohyeon: The line is short"]);
  // Without a message the subject already names who asks.
  expect(facts()).toEqual([days]);
});
