// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { closureFilingsQuery, type ClosureFiling } from "../api";
import { WorkplaceClosureFilings } from "./workplace-closure-filings";

beforeAll(() => loadCatalog("en"));

const filing: ClosureFiling = {
  id: "entry", closed_on: "2026-01-12", kind: "NTS_AMEND", source_record_id: "tax",
  source_url: "https://www.law.go.kr/", owner_user_id: "owner", owner_name: "Kim",
  confirmed_due_on: null, resolution: null, evidence_reference: null,
  resolved_at: null, resolved_by: null, withdrawn_at: null, version: 1,
};

async function render(items: ClosureFiling[], closed = true) {
  const client = new QueryClient();
  await client.fetchQuery({ ...closureFilingsQuery("workplace"), queryFn: async () => ({ items }) });
  return renderToStaticMarkup(<QueryClientProvider client={client}>
    <WorkplaceClosureFilings workplaceId="workplace" closed={closed} />
  </QueryClientProvider>);
}

test("the subsidiary filing exposes its owner and authority without inventing a deadline", async () => {
  const html = await render([filing]);
  expect(html).toContain(t("entityRecordClose.filing.NTS_AMEND"));
  expect(html.replace(/<[^>]*>/g, "")).toContain(filing.source_url);
  expect(html).toContain("Kim");
  expect(html).toContain(t("entityRecordClose.filing.record"));
  expect(html).not.toContain(t("entityRecordClose.filing.date"));
  expect(html).not.toContain(t("entityRecordClose.filing.NTS_CLOSE"));
});

test("a withdrawal retains the receipt and removes the action controls", async () => {
  const archived = { ...filing, resolution: "FILED" as const, evidence_reference: "R-147",
    resolved_by: "owner", resolved_at: "2026-01-13T03:00:00Z", withdrawn_at: "2026-01-14T03:00:00Z" };
  const html = await render([archived], false);
  expect(html).toContain("R-147");
  expect(html).not.toContain("<fieldset");
  expect(await render([], true)).toContain(t("entityRecordClose.filing.empty"));
  expect(await render([], false)).not.toContain(t("entityRecordClose.filing.title"));
});

test("insurance shows the authority rule and the date-confirmation control", async () => {
  const html = await render([{ ...filing, kind: "EI" }]);
  expect(html).toContain(t("entityRecordClose.filing.date"));
  expect(html).toContain(t("entityRecordClose.filing.rule.EI").replaceAll("'", "&#x27;"));
});

test("a pending read of an open workplace's filings holds no space it would give back", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <WorkplaceClosureFilings workplaceId="workplace" closed={false} />
  </QueryClientProvider>);
  expect(html).toBe("");
});
