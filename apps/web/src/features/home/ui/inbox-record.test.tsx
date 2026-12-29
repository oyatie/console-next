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

/** What the pane says of a leave item, text by text. */
const record = (over: Partial<AttentionInboxItem> = {}, message?: string) => {
  const item: AttentionInboxItem = {
    id: "leave_other_days:one", kind: "leave_other_days", lane: "turn", title: "Min Dohyeon", ref: "LV-1", urg: "wait", done: false, dueTone: "neutral",
    days_remaining: 9, can_decide: true, links: [{ kind: "my_leave", id: "one" }],
    context: { leave: { leave_type: "annual", partial_day_period: null, start_date: "2026-12-30", end_date: "2026-12-30", other_days: { asked_by: "Min Dohyeon", message, kept: false } } }, ...over,
  };
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RouterContextProvider router={createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) })}>
        <InboxRecord item={item} onBack={() => {}} />
      </RouterContextProvider>
    </QueryClientProvider>,
  );
  return html.replaceAll(/<[^>]*>/g, "|").split("|").filter(Boolean);
};
const reason = (message?: string) => {
  const texts = record({}, message);
  return texts.slice(texts.indexOf(t("home.inbox.record.reason")) + 1, texts.indexOf(t("home.inbox.record.original")));
};

test("what an approver wrote stands in the reason, under the days it is about", () => {
  const days = `${t("leave.type.annual")} · ${fmtDateShortWeekday("2026-12-30")}`;
  expect(reason("The line is short")).toEqual([days, "Min Dohyeon: The line is short"]);
  // Without a message the subject already names who asks.
  expect(reason()).toEqual([days]);
});

test("the applicant is told who asks, and the approver whose answer the request waits for", () => {
  const asked = record();
  expect(asked[asked.indexOf("Min Dohyeon") - 1]).toBe(t("entityRecord.corrections.requester"));
  expect(asked).toContain(t("home.inbox.filter.turn"));

  const waiting: Partial<AttentionInboxItem> = { id: "leave:one", kind: "leave_answer_waiting", lane: "waiting", title: "Oh Serin", who: "Oh Serin", links: [{ kind: "approval_run", id: "leave:one" }] };
  const waits = record(waiting);
  expect(waits).toContain(t("home.inbox.record.answerFrom", { name: "Oh Serin" }));
  expect(waits).toContain(t("home.inbox.record.original"));
  expect(waits).not.toContain(t("home.inbox.filter.waiting"));
  // The chip names whose answer it is; the reason says who asked, also without a message.
  expect(waits).not.toContain(t("home.inbox.column.owner"));
  expect(waits).toContain(t("leave.otherDays.by", { name: "Min Dohyeon" }));
  expect(record(waiting, "The line is short")).toContain("Min Dohyeon: The line is short");
});
