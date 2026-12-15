// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { BulkWhen } from "./bulk-when";

vi.mock("@tanstack/react-query", async (original) => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: () => ({ data: { domain: "lifecycle_transfer", items: [{ code: "REORG", label: "Reorganisation", active: true, requires_note: false }] }, isPending: false }),
}));

beforeAll(() => loadCatalog("ko"));
const when = (setup: boolean, demotion = false) => renderToStaticMarkup(
  <BulkWhen kind={demotion ? "PROMOTE" : "TRANSFER"} demotion={demotion} setup={setup} today="2026-12-16" date="2026-12-16" onDate={() => {}}
    code={null} onCode={() => {}} memo="" onMemo={() => {}} shown={{}} tried={false} heads={[]} />,
);

test("a bulk appointment during setup asks neither a reason nor a memo", () => {
  const html = when(true);
  expect(html).not.toContain(t("bulk.page.reason"));
  expect(html).not.toContain(t("bulk.page.memo"));
});

test("after go-live a bulk appointment asks its reason and memo", () => {
  const html = when(false);
  expect(html).toContain(t("bulk.page.reason"));
  expect(html).toContain(t("bulk.page.memo"));
});

test("a bulk demotion during setup keeps its reason and memo: the server still asks them", () => {
  const html = when(true, true);
  expect(html).toContain(t("bulk.page.reason"));
  expect(html).toContain(t("bulk.page.memo"));
});
