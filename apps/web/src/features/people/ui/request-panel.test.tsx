// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import type { ChangeRequest } from "../api";
import { RequestPanelBody } from "./request-panel";

vi.mock("../api", async (original) => ({ ...(await original<object>()), mySub: () => "me" }));
beforeAll(() => loadCatalog("en"));

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const address = (road: string) => ({ source: "MANUAL_UNVERIFIED", road_addr_part1: road, si_nm: "Seoul", sgg_nm: "Gangnam-gu" });
type Values = components["schemas"]["ChangeRequestValues"];
const read: Values = { changes: [{ field: "address", before: address("1 First Road"), after: address("2 Second Road") }] };
const html = (over: Partial<ChangeRequest>, values: Values | null = read) => {
  const r = {
    id: "r-1", kind: "PROFILE_CORRECTION", subject_type: "EMPLOYEE", subject_id: "e-1", subject_name: "Worker One", status: "OPEN", can_review: true,
    payload: { changes: { address: "••••" } }, reason_code: "SELF_SERVICE", requested_by: "u-1", created_at: "2026-12-23T01:05:00Z", ...over,
  } as unknown as ChangeRequest;
  // The one read of this pane.
  const qc = new QueryClient({ defaultOptions: { queries: values ? { initialData: values } : {} } });
  return renderToStaticMarkup(<QueryClientProvider client={qc}><RouterContextProvider router={router}><RequestPanelBody r={r} onDecided={() => {}} /></RouterContextProvider></QueryClientProvider>);
};
const pane = (over: Partial<ChangeRequest>, values?: Values) => html(over, values).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
/** The button that makes the change can be pressed. */
const applies = (markup: string) => !new RegExp(`<button(?=[^>]*\\sdisabled)[^>]*>${t("requests.decide.APPLY")}<`).test(markup);

test("whoever decides an address reads the old one and the new one, and that the employee asked", () => {
  const open = pane({});
  expect(open).toContain(`${t("empCard.f.address")} 1 First Road → 2 Second Road`);
  expect(open).toContain(t("requests.reason.SELF_SERVICE"));
  expect(open).not.toContain(t("enum.unknown"));
});

test("once decided the values are masked again, although the pane had read them", () => {
  const closed = pane({ status: "APPLIED" });
  expect(closed).toContain(`${t("empCard.f.address")} ••••`);
  expect(closed).not.toContain("First Road");
});

test("a request of another kind asks for no values", () => {
  const other = pane({ kind: "OTHER", payload: {} });
  expect(other).not.toContain(t("requests.changes"));
});

test("nobody approves a value they have not seen: past the hourly limit the change is closed and says from when", () => {
  expect(applies(html({}))).toBe(true);
  const masked: Values = { changes: [{ field: "address", after: "••••" }], readable_at: "2026-12-28T01:40:00Z" };
  const limited = html({}, masked);
  expect(applies(limited)).toBe(false);
  expect(limited).toContain(t("requests.values.again", { at: "10:40" }));
  expect(limited).toContain(`>${t("requests.decide.DECLINE")}<`);
  expect(limited).not.toContain("Second Road");
});

test("while the values load the change is closed, and a request without values is not", () => {
  expect(applies(html({}, null))).toBe(false);
  expect(applies(html({ kind: "OTHER", payload: {} }, null))).toBe(true);
});
