// SPDX-License-Identifier: LicenseRef-Proprietary
// The account tab of the person beside the roster: an account that is missing can be invited right there.
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { RosterPanelTabBody } from "./roster-console-panel-tabs";

vi.mock("./account-login", () => ({ LoginActs: ({ u, left }: { u: { id: string }; left: boolean }) => `acts on ${u.id}, left: ${left}` }));
vi.mock("@tanstack/react-router", () => ({ Link: () => null, useNavigate: () => vi.fn() }));
const works = vi.hoisted(() => ({ elsewhere: false }));
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<object>(), useQuery: () => ({ data: { items: [], works_elsewhere: works.elsewhere } }) }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => () => true, useMayInvite: () => true }));
vi.mock("./account-login", () => ({ LoginActs: () => null }));
beforeAll(() => loadCatalog("en"));

const body = (account: object | undefined, status = "ACTIVE") => renderToStaticMarkup(<RosterPanelTabBody
  {...({ active: "account", d: { employee: { id: "e1", name: "Person", status } }, c: {}, monthNum: 1, employmentItems: [], personalItems: [], summaryItems: [], events: [],
    recentEvents: [], certsItems: [], attMonthData: undefined, next: null, account, openCard: () => {} } as unknown as Parameters<typeof RosterPanelTabBody>[0])} />);

test("somebody without an account is invited from the tab that says so", () => {
  const html = body({ linked: undefined });
  expect(html).toContain(t("people.panel.account.unlinked"));
  expect(html).toContain(t("people.account.invite"));
});

test("the login on file is blocked and gets a new code from the same tab", () => {
  expect(body({ linked: { id: "a1", is_active: true } })).toContain("acts on a1, left: false");
  const closed = body({ linked: { id: "a1", is_active: false } }, "EXITED");
  expect(closed).toContain("acts on a1, left: true");
  expect(closed).toContain(t("accounts.inactive"));
  // Not for this reader: the tab names no account and offers nothing on it.
  expect(body(undefined)).not.toContain("acts on");
});

test("an account on file, somebody who left, and an unread directory offer no invite", () => {
  expect(body({ linked: { id: "a1", sign_in_id: "person@company" } })).not.toContain(t("people.account.invite"));
  expect(body({ linked: undefined }, "EXITED")).not.toContain(t("people.account.invite"));
  // Not read, or not for this reader: never "not linked".
  expect(body(undefined)).not.toContain(t("people.panel.account.unlinked"));
  expect(body(undefined)).not.toContain(t("people.account.invite"));
});

test("somebody who also works elsewhere: the tab says who manages the account and offers no invite", () => {
  works.elsewhere = true;
  const html = body({ linked: undefined });
  works.elsewhere = false;
  expect(html).toContain(t("accounts.code.works_elsewhere_too"));
  expect(html).not.toContain(t("people.account.invite"));
});
