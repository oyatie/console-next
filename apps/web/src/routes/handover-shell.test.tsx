// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { HandoverShell } from "./handover-shell";

const holder = { account_id: "u-ops-1", display_name: "Kim Ops", sign_in_id: "ops1@acme.kr", has_recovery_contact: true };
const next = { account_id: "u-2", display_name: "Lee Next", sign_in_id: "next@acme.kr" };
vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: { account_id: holder.account_id, max_holders: 2, holders: [holder], candidates: [next] }, isPending: false }),
}));
vi.mock("@tanstack/react-router", async (original) => ({ ...(await original<object>()), useNavigate: () => vi.fn() }));
vi.mock("../lib/react/command", () => ({ useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }) }));

beforeAll(() => loadCatalog("ko"));

test("the last holder after the last day sees whom they can name, the way out and nothing else", () => {
  const html = renderToStaticMarkup(<HandoverShell />);
  expect(html).toContain(t("accounts.ops.handover"));
  expect(html).toContain(t("account.opsSecurity.designateCommit"));
  expect(html).toContain(t("shell.logout"));
  expect(html).not.toContain(t("account.opsSecurity.contact"));
});
