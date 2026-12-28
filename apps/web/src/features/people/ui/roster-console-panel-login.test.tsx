// SPDX-License-Identifier: LicenseRef-Proprietary
// The account tab of the person beside the roster: a stolen phone is answered right there.
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { RosterPanelTabBody } from "./roster-console-panel-tabs";

vi.mock("./account-login", () => ({ LoginActs: ({ u, left }: { u: { id: string }; left: boolean }) => `acts on ${u.id}, left: ${left}` }));
vi.mock("@tanstack/react-router", () => ({ Link: () => null, useNavigate: () => vi.fn() }));
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<object>(), useQuery: () => ({ data: undefined }) }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => () => true, useMayInvite: () => true }));
beforeAll(() => loadCatalog("en"));

const body = (linked: object | undefined, status = "ACTIVE") => renderToStaticMarkup(<RosterPanelTabBody
  {...({ active: "account", d: { employee: { id: "e1", name: "Person", status } }, c: {}, monthNum: 1, employmentItems: [], personalItems: [], summaryItems: [], events: [],
    recentEvents: [], certsItems: [], attMonthData: undefined, next: null, account: { linked }, openCard: () => {} } as unknown as Parameters<typeof RosterPanelTabBody>[0])} />);

test("the login on file is blocked and gets a new code from the account tab", () => {
  expect(body({ id: "a1", is_active: true })).toContain("acts on a1, left: false");
  const closed = body({ id: "a1", is_active: false }, "EXITED");
  expect(closed).toContain("acts on a1, left: true");
  expect(closed).toContain(t("accounts.inactive"));
  expect(body(undefined)).not.toContain("acts on");
});
