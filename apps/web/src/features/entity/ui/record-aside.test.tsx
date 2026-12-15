// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { LegalEntity, Revision } from "@console/api/pending";
import { entityEndQuery, entityHistoryQuery, registrationChecksQuery, registrationHistoryQuery } from "../api";
import { RecordAside } from "./record-aside";

beforeAll(() => loadCatalog("ko"));

const rev = (version: number, at: string, changes: Revision["changes"], reason_code?: string): Revision =>
  ({ version, effective_from: "2026-12-15", recorded_at: `2026-12-15T05:${at}:00Z`, change_mode: "SETUP", reason_code, actor_name: "Ops", changes });
const e = {
  id: "entity", biz_kind: "CORPORATION", can_manage: true, current: { name: "New Co", representatives: [], directors: [] },
  registrations: [{ id: "reg-1", closed_on: null, brn: { value: "0008600023", display: "000-86-00023" }, current: { opened_on: "2020-03-02", business_types: [] }, verification: { status: "UNVERIFIED" } }],
  workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
  regular_workers: { value: null, status: "HOLD", live_headcount: 0, missing: [], basis: "LSA_DECREE_7_2" },
} as unknown as LegalEntity;

test("the aside's history lists the certificate's number correction and address change beside the entity's own", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  const seed = (query: object, data: unknown) => client.prefetchQuery({ ...query, queryFn: async () => data } as never);
  await seed(entityHistoryQuery("entity"), { items: [rev(2, "56", [{ field: "name", before: "Old Co", after: "New Co" }], "CORRECTION"), rev(1, "50", [])] });
  await seed(registrationHistoryQuery("reg-1"), { items: [
    rev(2, "59", [{ field: "business_address", before: "Teheran-ro 152", after: "Teheran-ro 152, 3F 301" }], "CHANGE"),
    rev(0, "58", [{ field: "brn", before: "0008100014", after: "0008600023" }], "TYPO"),
    rev(1, "50", []),
  ] });
  await seed(entityEndQuery("entity"), { delete: { allowed: true, refusal: null } });
  await seed(registrationChecksQuery("reg-1"), { items: [], latest_status: null, latest_validate: null, availability: { available: false, reason: "NOT_CONFIGURED" } });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}><RouterContextProvider router={router}>
      <RecordAside e={e} phase="SETUP" depts={0} docs={[]} act={{} as never} onTab={() => {}} />
    </RouterContextProvider></QueryClientProvider>,
  );
  const timeline = html.slice(html.indexOf('id="hist-title"'));
  // Newest first: the address change, the number correction (a correction, never a plain change), then the rename.
  const address = timeline.indexOf("Teheran-ro 152, 3F 301");
  const number = timeline.indexOf(t("entityRecord.hf.brn"));
  const rename = timeline.indexOf("Old Co");
  expect(address).toBeGreaterThan(0);
  expect(number).toBeGreaterThan(address);
  expect(rename).toBeGreaterThan(number);
  expect(timeline.slice(address, number).split(`<b>${t("entityRecord.history.corrected")}</b>`)).toHaveLength(2);
  // The certificate's own first revision is the entity's registration, told once.
  expect(timeline.split(`<b>${t("entityRecord.history.created")}</b>`)).toHaveLength(2);
  expect(html).toContain(t("entityRecord.history.all", { count: 5 }));
});
