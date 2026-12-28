// SPDX-License-Identifier: LicenseRef-Proprietary
// oxlint-disable react/forbid-elements -- Native links make the router mock's semantics observable.
import type { ReactNode } from "react";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { configure } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ApiError } from "../../../reference/authz/api";
import { queryPath } from "../../../lib/query";
import { OpsUsageCard } from "./ops-usage";
import { PersonAccess } from "./person-access";

const state = vi.hoisted(() => ({ me: "actor" as string | undefined,
  accounts: [] as { id: string; display_name: string; has_passkey: boolean; is_active: boolean; login_closed_at?: string; employee_id?: string; employee_name?: string; employee_number?: string }[],
  isOps: false,
  formerJob: undefined as { company: string; last_day: string } | undefined,
  command: undefined as { run: (id: string) => Promise<unknown>; invalidates?: readonly string[] } | undefined,
  opsUsageStatus: 200 as 200 | 403 | 503,
  opsUsageRows: [{ at: "2026-11-10T01:23:00Z", account_id: "a", method: "GET", path: "/api/v1/employees" }],
}));
vi.mock("@tanstack/react-query", () => ({
  useQuery: (target: Parameters<typeof queryPath>[0]) => {
    const key = queryPath(target);
    if (key === "/api/v1/access/ops-usage") {
      if (state.opsUsageStatus === 403) return { data: undefined, error: new ApiError(403, "forbidden", "forbidden"), isPending: false, isError: true, refetch: vi.fn() };
      if (state.opsUsageStatus === 503) return { data: undefined, error: new ApiError(503, "service_unavailable", "unavailable"), isPending: false, isError: true, refetch: vi.fn() };
      return { data: state.opsUsageRows, error: null, isPending: false, isSuccess: true, isError: false, refetch: vi.fn() };
    }
    return { data: { entries: [], items: [], phase: "SETUP", is_ops: state.isOps, former_job: state.formerJob }, isPending: false };
  },
}));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a> }));
vi.mock("./use-access-context", () => ({ useAccessContext: () => ({ accounts: state.accounts, cat: { data: { domains: [] } }, roles: [], rolesLoaded: true, me: state.me, meQ: { isPending: false, data: true, error: null, refetch: vi.fn() } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (command: typeof state.command) => { state.command = command; return { mutate: vi.fn(), isPending: false, error: null }; } }));
vi.mock("./use-reasons", () => ({ useReasons: () => ({ codes: [] }) }));
vi.mock("./access-head", () => ({ AccessHead: () => null, AccessNavTabs: () => null }));
vi.mock("./grant-change", () => ({ GrantChange: () => null }));
vi.mock("./grant-sheet", () => ({ GrantSheet: () => <div data-grant-sheet /> }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { state.me = "actor"; state.isOps = false; state.formerJob = undefined; state.command = undefined; state.opsUsageStatus = 200; });

test("an unknown account uses the generic card title without an empty name interpolation", () => {
  state.accounts = [];
  const html = renderToStaticMarkup(<PersonAccess accountId="unknown" onGrant={() => undefined} />);
  expect(html).toContain(t("access.person.title"));
  expect(html).not.toContain(t("access.person.can", { name: "" }));
});

test("a whitespace-only account name uses the same nonempty fallback as its person label", () => {
  state.accounts = [{ id: "a", display_name: " ", has_passkey: true, is_active: true }];
  expect(renderToStaticMarkup(<PersonAccess accountId="a" onGrant={() => undefined} />)).toContain(t("access.person.can", { name: t("people.label.unnamed") }));
});

test("after an exit the page says that the login is closed and since when, not that a passkey is missing", () => {
  state.accounts = [{ id: "a", display_name: "Account", has_passkey: false, is_active: false, login_closed_at: "2026-12-01T00:00:00Z" }];
  const html = renderToStaticMarkup(<PersonAccess accountId="a" onGrant={() => undefined} />);
  expect(html).toContain(`${t("accounts.inactive")} · ${fmtDate("2026-12-01T00:00:00Z")}`);
  expect(html).not.toContain(t("access.account.noPasskey"));
});

test("the linked person's identity is inside its record link and shown once", () => {
  state.accounts = [{ id: "a", display_name: "Account", has_passkey: true, is_active: true, employee_id: "employee", employee_name: "Employee", employee_number: "EMP-1" }];
  const html = renderToStaticMarkup(<PersonAccess accountId="a" onGrant={() => undefined} />);
  const link = html.match(/<a href="\/people\/\$id">([\s\S]*?)<\/a>/)?.[1] ?? "";
  expect(link.replace(/<[^>]*>/g, "")).toBe("EmployeeEMP-1");
  expect(html.replace(/<[^>]*>/g, "").match(/EMP-1/g)).toHaveLength(1);
  state.accounts[0]!.employee_id = undefined;
  const unlinked = renderToStaticMarkup(<PersonAccess accountId="a" onGrant={() => undefined} />);
  expect(unlinked).not.toContain('href="/people/$id"');
  expect(unlinked.replace(/<[^>]*>/g, "").match(/EMP-1/g)).toHaveLength(1);
});

test.each([false, true])("the served ops fact removes the grant action and direct-link sheet (%s)", isOps => {
  state.accounts = [{ id: "a", display_name: "운영 계정", has_passkey: true, is_active: true }];
  state.isOps = isOps;
  const html = renderToStaticMarkup(<PersonAccess accountId="a" grant onGrant={() => undefined} />);
  expect(/<button[^>]*>.*?권한 부여<\/button>/.test(html)).toBe(!isOps);
  expect(html.includes("data-grant-sheet")).toBe(!isOps);
  if (isOps) {
    expect(html).toContain(t("access.person.ops"));
    expect(html).not.toContain(t("access.grants.count", { count: 0 }));
    expect(html).toContain(t("access.person.opsLog.title"));
    expect(html).toContain(t("access.person.opsLog.resource.employees"));
    expect(html).toContain('title="GET /api/v1/employees"');
  }
});

test("OpsUsageCard omits completely on 403 and shows error state on 503", () => {
  state.opsUsageStatus = 403;
  expect(renderToStaticMarkup(<OpsUsageCard />)).toBe("");
  state.opsUsageStatus = 503;
  const outage = renderToStaticMarkup(<OpsUsageCard />);
  expect(outage).toContain(t("access.person.opsLog.title"));
  expect(outage).toContain(t("common.loadFailed.title"));
});

// Who I am carries the phase that decides whether the sheet asks a reason: until it is read the sheet waits, so it
// never hides a reason the server requires after go-live.
test("the grant sheet waits for who I am before it opens", () => {
  state.accounts = [{ id: "a", display_name: "Account", has_passkey: true, is_active: true }];
  state.me = undefined;
  expect(renderToStaticMarkup(<PersonAccess accountId="a" grant onGrant={() => undefined} />)).not.toContain("data-grant-sheet");
});

test("somebody who left one job and works on in another: the page asks once about the roles from before", async () => {
  state.accounts = [{ id: "a", display_name: "Account", has_passkey: true, is_active: true }];
  const page = () => renderToStaticMarkup(<PersonAccess accountId="a" onGrant={() => undefined} />);
  expect(page()).not.toContain(t("access.former.keep"));

  state.formerJob = { company: "First Co", last_day: "2026-11-30" };
  const asked = page();
  expect(asked).toContain(t("access.former.check", { company: "First Co", date: fmtDate("2026-11-30") }));
  expect(asked).toContain(t("access.former.keep"));

  const sent: string[] = [];
  vi.stubGlobal("fetch", async (request: Request) => {
    sent.push(`${request.method} ${new URL(request.url).pathname}`);
    return Response.json({ account_id: "a", as_of: "2026-12-28T00:00:00Z" });
  });
  configure({ baseUrl: "https://console.test", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  await state.command!.run("a");
  vi.unstubAllGlobals();
  expect(sent).toEqual(["POST /api/v1/access/accounts/a/keep-roles"]);
  expect(state.command!.invalidates).toContain("/api/v1/me/action-inbox");
});
