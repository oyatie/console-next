// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import { AccountLinkContent as AccountLinkCard } from "./account-link-content";

const state = vi.hoisted(() => ({
  hasLinked: true,
  elsewhere: false,
  linked: { id: "account", display_name: "김하나", is_active: true, roles: [] },
  waiting: [] as object[],
  error: undefined as unknown,
  run: undefined as undefined | ((input: { id: string; employeeId: string | null; requestId?: string }) => Promise<unknown>),
  assertion: vi.fn(), patch: vi.fn(),
}));
vi.mock("@console/api", async (original) => (await import("./account-link-test-api")).accountLinkApi(await original<object>(), state));
vi.mock("@tanstack/react-query", () => ({ useQuery: (target: { queryKey?: readonly unknown[] }) =>
  target.queryKey?.[0] === "/api/v1/users/account-link-requests" ? { data: { items: state.waiting } } : {} }));
vi.mock("@tanstack/react-router", () => ({ Link: () => null, useNavigate: () => vi.fn() }));
vi.mock("./self-account-link", () => ({ SelfAccountLink: () => null }));
vi.mock("./use-linked-account", () => ({
  directorySearch: () => ({}), useLinkedAccount: () => ({ mine: { isSuccess: true, data: { works_elsewhere: state.elsewhere } }, linked: state.hasLinked ? state.linked : undefined }),
}));
vi.mock("../../../lib/react/command", async (original) => ({ ...await original<object>(), useCommand: (opts: { run: typeof state.run }) => {
  // The page's own command comes first; the block, the menu and the waiting request bring theirs after it.
  state.run ??= opts.run;
  return { error: state.error, mutate: vi.fn() };
} }));
const card = () => renderToStaticMarkup(<AccountLinkCard employee={{ id: "employee", name: "김하나" } as Parameters<typeof AccountLinkCard>[0]["employee"]} manage />);
beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.hasLinked = true; state.elsewhere = false; state.linked.id = "account"; state.waiting = []; state.error = undefined; state.run = undefined;
  state.assertion.mockReset().mockResolvedValue({ ceremony_id: "ceremony", credential: {} });
  state.patch.mockReset().mockResolvedValue({});
});

test("a link change obtains a fresh assertion before calling PATCH", async () => {
  card();
  await state.run!({ id: "account", employeeId: null });
  expect(state.assertion).toHaveBeenCalledOnce();
  expect(state.patch).toHaveBeenCalledWith("/api/v1/users/{id}", expect.objectContaining({
    body: expect.objectContaining({ employee_id: null, step_up: { ceremony_id: "ceremony", credential: {} } }),
  }));
});
test("a waiting request is shown as pending rather than as an applied link", () => {
  state.waiting = [{ request_id: "request", requested_by: "01a15d08-533d-780f-8624-5284d9060bf9", requester_name: "김요청", user_id: "account", user_name: "김하나", employee_id: null, employee_name: null }];
  const html = card();
  expect(html).toContain("확인 대기");
  expect(html).not.toContain("01a15d08-533d-780f-8624-5284d9060bf9");
  expect(html).toContain("김하나 → 연결 안 됨 · 요청자 김요청");
  expect(html).not.toContain("정정 기록");
  expect(html).not.toContain("패스키로 확인하고 승인");
});
test.each([true, false])("somebody who also works elsewhere (linked: %s): no link change is offered, and why is said", (linked) => {
  state.elsewhere = true; state.hasLinked = linked;
  const html = card();
  expect(html).toContain(t("accounts.code.works_elsewhere_too"));
  expect(html).not.toContain("<button");
});
test("one cannot offer a change of the signed-in account's own link", () => {
  state.linked.id = "01a15d08-533d-780f-8624-5284d9060bf9";
  expect(card()).not.toContain("계정 더 보기");
  expect(card()).not.toContain("로그인 차단");
});

test("approval sends the stored request reference with its own fresh assertion", async () => {
  card();
  await state.run!({ id: "account", employeeId: null, requestId: "pending-request" });
  expect(state.assertion).toHaveBeenCalledOnce();
  expect(state.patch).toHaveBeenCalledWith("/api/v1/users/{id}", expect.objectContaining({
    body: expect.objectContaining({ account_link_request_id: "pending-request", employee_id: null }),
  }));
});

test("a failed local passkey check never sends a link change", async () => {
  state.assertion.mockRejectedValue(new Error("passkey_cancelled"));
  card();
  await expect(state.run!({ id: "account", employeeId: null })).rejects.toThrow("passkey_cancelled");
  expect(state.patch).not.toHaveBeenCalled();
});

test("a pending account absent from the search uses its returned name, never its id", () => {
  state.hasLinked = false;
  const userId = "01a15d08-533d-780f-8624-5284d9060bfa";
  state.waiting = [{ request_id: "request", requested_by: "other", requester_name: "김요청", user_id: userId, user_name: "김계정", employee_id: "employee", employee_name: "김하나" }];
  const html = card();
  expect(html).toContain("김계정 → 김하나 · 요청자 김요청");
  expect(html).not.toContain('role="combobox"');
  expect(html).not.toContain(userId);
});

test.each([
  ["ko", "이미 다른 계정에 연결된 직원입니다"],
  ["en", "This employee is already linked to another account"],
] as const)("an occupied employee refusal uses shared %s copy", async (locale, copy) => {
  await loadCatalog(locale);
  i18n.set(locale);
  const { ApiError } = await vi.importActual<typeof import("@console/api")>("@console/api");
  state.error = new ApiError(409, "account_link.refuse.employee_taken", "server fallback");
  const html = card();
  expect(html).toContain(copy);
  expect(html).toContain("account_link.refuse.employee_taken");
  expect(html).not.toContain("server fallback");
  i18n.set("ko");
});
