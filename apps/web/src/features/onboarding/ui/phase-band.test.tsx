import { beforeAll, afterEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { PageHead } from "../../../ui/page-head/page-head";
import { PhaseBand } from "../../../shell/phase-band";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { phase: "OPERATING", items: [{ key: "onboarding.receipt_days", value: 2 }] }, isPending: false, isError: false }) }));
// The band's page is the router's presented leaf match.
vi.mock("@tanstack/react-router", () => ({ useMatches: () => "/" }));

// Model the timestamp captured by the mounted setup shell, before its go-live response arrives.
const times = vi.hoisted(() => ({ mounted: Date.parse("2026-10-09T00:00:00Z"), updatedAfter: 2000 }));
vi.mock("./use-setup", () => ({ useSetupChecklist: () => ({ phaseQ: {
  data: { phase: "OPERATING", go_live_at: "2026-10-09T00:00:01Z" },
  dataUpdatedAt: times.mounted + times.updatedAfter, isPending: false,
} }) }));
vi.mock("react", async (original) => {
  const react = await original<typeof import("react")>();
  return { ...react, useState: (initial: unknown) => initial === Date.now ? [times.mounted, () => undefined] : react.useState(initial) };
});
beforeAll(() => loadCatalog("ko"));
afterEach(() => { times.updatedAfter = 2000; vi.useRealTimers(); });

test("an already mounted setup shell shows the reminder when a later go-live response arrives", () => {
  vi.useFakeTimers();
  vi.setSystemTime(times.mounted + 2000);
  const content = "route content";
  const html = renderToStaticMarkup(<PhaseBand><PageHead title={content} /></PhaseBand>);
  expect(html).toContain(t("setup.receipt.started.title"));
  expect(html).toContain("route content");
});

test("the operating reminder stays present when the server clock is ahead of the client", () => {
  times.updatedAfter = 500; // the response says OPERATING; its server timestamp is 500 ms ahead
  vi.useFakeTimers();
  vi.setSystemTime(times.mounted + 500);
  const content = "route content";
  const html = renderToStaticMarkup(<PhaseBand><PageHead title={content} /></PhaseBand>);
  expect(html).toContain(t("setup.receipt.started.title"));
  expect(html).toContain(content);
});
