// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { useContext } from "react";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { ApiError, session } from "@console/api";
import type { Checklist } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { PageHead } from "../ui/page-head/page-head";
import { PageHeadingLevel, PagePhase } from "../ui/page/page-scope";
import { ReadSkeleton } from "../ui/skeleton/skeleton";
import { checklist } from "../../../../e2e/mock/fixtures";
import { PhaseBand } from "./phase-band";
import { queryPath } from "../lib/query";

const state = vi.hoisted(() => ({ data: undefined as Checklist | undefined, phase: "OPERATING" as string | undefined,
  error: null as unknown, accessError: false, checklistPending: true, days: 2 as unknown, effectiveRead: true, capabilityRead: true }));
vi.mock("@tanstack/react-query", () => ({ useQuery: (q: Parameters<typeof queryPath>[0]) => ({
  data: queryPath(q) === "/api/v1/settings" ? { items: [{ key: "onboarding.receipt_days", value: state.days }] }
    : state.phase ? { phase: state.phase, is_ops: state.effectiveRead, entries: [] } : undefined,
  isSuccess: !state.accessError, failureCount: state.accessError ? 1 : 0,
}) }));
// The band's page is the router's presented leaf match.
vi.mock("@tanstack/react-router", () => ({ useMatches: () => "/" }));
vi.mock("../features/onboarding/ui/use-setup", () => ({ useSetupChecklist: () => {
  const q = { data: state.data, dataUpdatedAt: 0, isPending: state.checklistPending && state.data === undefined, isError: !!state.error, failureCount: state.error ? 1 : 0, error: state.error };
  return { q, phaseQ: q, readable: state.capabilityRead };
} }));
beforeAll(() => loadCatalog("ko"));
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); state.phase = "OPERATING"; state.data = undefined; state.error = null; state.accessError = false; state.checklistPending = true; state.days = 2; state.effectiveRead = true; state.capabilityRead = true; });
const tabs = "Tabs", content = "route content";
const render = () => renderToStaticMarkup(<PhaseBand><PageHead title="Route" tabs={<nav>{tabs}</nav>} /><p>{content}</p></PhaseBand>);

function PhaseRead() {
  return <output>{String(useContext(PagePhase).settled)}</output>;
}
const settled = () => renderToStaticMarkup(<PhaseBand><PhaseRead /></PhaseBand>);

test.each(["effectiveRead", "capabilityRead"] as const)("an identity timestamp cannot reveal the receipt without %s", missing => {
  state[missing] = false;
  const html = renderToStaticMarkup(<PhaseBand operatingSince={new Date().toISOString()}><PageHead title="Route" /></PhaseBand>);
  expect(html).toContain('data-phase-pending="true"');
  expect(html).not.toContain('data-phase-band="started"');
});

test.each([[503, true], [403, false]] as const)("an operating identity receipt after a checklist %i", (status, visible) => {
  state.error = new ApiError(status, "read_failed", "unavailable");
  const html = renderToStaticMarkup(<PhaseBand operatingSince={new Date().toISOString()}><PageHead title="Route" /></PhaseBand>);
  expect(html.includes('data-phase-band="started"')).toBe(visible);
});

test("the phase hold leaves the read layout owned by the mounted page", () => {
  const html = renderToStaticMarkup(<main><PhaseBand><ReadSkeleton layout="record" /></PhaseBand></main>);
  expect(html.match(/data-read-layout=/g)).toHaveLength(1);
  expect(html).toContain('data-read-layout="record"');
  expect(html).toContain('data-phase-pending="true" inert="" aria-hidden="true"');
  expect(html).toContain(`aria-label="${t("common.loading")}"`);
});

test("access must answer or fail before the shared phase settles", () => {
  state.phase = undefined;
  state.data = checklist;
  expect(settled()).toContain(">false<");
  state.accessError = true;
  state.data = undefined;
  expect(settled()).toContain(">false<");
  state.error = new ApiError(503, "read_failed", "unavailable");
  expect(settled()).toContain(">true<");
});

test("a disabled checklist settles without waiting for the hold deadline", () => {
  state.checklistPending = false;
  expect(settled()).toContain(">true<");
});

test("setup settles without waiting for the checklist", () => {
  state.phase = "SETUP";
  expect(settled()).toContain(">true<");
});

test.each([403, 503])("operating waits for the checklist, and a %s settles it", status => {
  expect(settled()).toContain(">false<");
  expect(render()).toContain('data-phase-pending="true"');
  expect(render()).toContain('inert=""');
  expect(render()).toContain("<header");
  state.error = new ApiError(status, "read_failed", "unavailable");
  expect(settled()).toContain(">true<");
  expect(render()).toContain("<header");
});

test("a cold checklist outage adds no phase or alert card", () => {
  state.error = new ApiError(503, "service_unavailable", "busy");
  const html = render();
  expect(html).not.toContain("data-phase-band");
  expect(html).not.toContain('role="alert"');
  expect(html).toContain("route content");
});

test.each([null, "2020-01-01T00:00:00Z"])("operating without a current receipt renders nothing: %s", go_live_at => {
  state.data = { ...checklist, go_live_at };
  expect(render()).not.toContain("data-phase-band");
});

test.each([undefined, 0, -1, "2", NaN, Infinity])("invalid or disabled duration %s never invents a receipt window", days => {
  state.days = days;
  state.data = { ...checklist, go_live_at: new Date().toISOString() };
  expect(render()).not.toContain("data-phase-band");
});

test("the receipt is past tense, readable text, directly under the heading and before tabs", () => {
  state.data = { ...checklist, go_live_at: new Date().toISOString() };
  const html = render();
  expect(html).toContain(t("setup.receipt.started.title"));
  expect(html).toContain(`>${t("setup.receipt.started.detail")}<`);
  expect(html).not.toContain("→");
  expect(html).not.toContain('data-phase="operating"');
  expect(html.indexOf("</h1>")).toBeLessThan(html.indexOf("data-phase-band"));
  expect(html.indexOf("data-phase-band")).toBeLessThan(html.indexOf("<nav>"));
});

test("the configured window expires, rather than the previous fixed seven days", () => {
  state.data = { ...checklist, go_live_at: new Date(Date.now() - 3 * 86400000).toISOString() };
  expect(render()).not.toContain("data-phase-band");
  state.days = 4;
  expect(render()).toContain("data-phase-band");
});

test("setup names the next unfinished server step, without cached steps after a refusal", () => {
  state.phase = "SETUP";
  state.data = { ...checklist, phase: "SETUP", go_live_at: null, steps: [
    { key: "entity", state: "done" }, { key: "workplace", state: "todo" },
  ] as Checklist["steps"] };
  expect(render()).toContain(t("setup.step.workplace"));
  expect(render()).not.toContain(t("setup.step.entity"));
  state.error = new ApiError(403, "forbidden", "refused");
  expect(render()).not.toContain(t("setup.step.workplace"));
});

test("refetch failure retains a previously answered receipt without another alert", () => {
  state.data = { ...checklist, go_live_at: new Date().toISOString() };
  state.error = new ApiError(503, "service_unavailable", "busy");
  expect(render()).toContain(t("setup.receipt.started.title"));
  expect(render()).not.toContain('role="alert"');
});

test("dismissal is principal-specific and optional storage cannot break rendering", () => {
  vi.spyOn(session, "principal", "get").mockReturnValue('["tenant","viewer"]');
  state.data = { ...checklist, go_live_at: new Date().toISOString() };
  vi.stubGlobal("localStorage", { getItem: () => `OPERATING:${state.data!.go_live_at}` });
  expect(render()).not.toContain("data-phase-band");
  vi.stubGlobal("localStorage", { getItem: () => { throw new Error("blocked"); } });
  expect(render()).toContain(t("setup.receipt.started.title"));
});

test("embedded page heads do not duplicate the receipt", () => {
  state.data = { ...checklist, go_live_at: new Date().toISOString() };
  const html = renderToStaticMarkup(<PhaseBand><PageHead title="Route" /><PageHeadingLevel value={2}><PageHead title="Section" /></PageHeadingLevel></PhaseBand>);
  expect(html.match(/data-phase-band=/g)).toHaveLength(1);
});
