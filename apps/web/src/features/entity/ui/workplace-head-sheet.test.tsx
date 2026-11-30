// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { Workplace } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import type { Composer } from "../../../ui/composer/composer";
import { commitLabel } from "../../../ui/composer/actions";
import { WorkplaceHeadSheet } from "./workplace-head-sheet";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [] }, isPending: false }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({}) }));
vi.mock("../../../ui/composer/composer", async () => {
  const { commitLabel } = await import("../../../ui/composer/actions");
  return { Composer: (p: Parameters<typeof Composer>[0]) => <button type="submit">{commitLabel(p.action!)}</button> };
});
beforeAll(() => loadCatalog("ko"));

// The sheet appoints a 사업장장: its commit names that post, never a department's 부서장.
test("the workplace head sheet commits a 사업장장 appointment", () => {
  const html = renderToStaticMarkup(<WorkplaceHeadSheet w={{ id: "wp-1", name: "가람센터", head: null } as unknown as Workplace} onClose={vi.fn()} />);
  expect(html).toContain(`>${t("workplace.head.appoint")}</button>`);
  expect(html).not.toContain(commitLabel({ kind: "orgHead", mode: "assign" }));
});
