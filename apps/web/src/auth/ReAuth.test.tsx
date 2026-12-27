// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ButtonHTMLAttributes, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { syncDraftPrincipal, useDraft } from "../lib/react/use-draft";
import ReAuth from "./ReAuth";
import { consentDestination } from "../lib/react/session";

const view = vi.hoisted(() => ({
  reason: "session_expired", rendering: false, index: 0, states: [] as unknown[],
  navigate: vi.fn(), logout: vi.fn(), cleanups: [] as (() => void)[], buttons: new Map<string, () => void>(),
}));
vi.mock("@console/api", async (original) => ({
  ...await original<typeof import("@console/api")>(),
  logout: view.logout,
  session: { principal: "account-a", get ended() { return view.reason; }, subscribe: () => () => undefined },
}));
vi.mock("react", async (original) => {
  const react = await original<typeof import("react")>();
  return {
    ...react,
    useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot(),
    useLayoutEffect: (effect: () => (() => void) | void) => {
      const cleanup = effect();
      if (cleanup) view.cleanups.push(cleanup);
    },
    useState: <T,>(initial: T | (() => T)) => {
      if (!view.rendering) return react.useState(initial);
      const index = view.index++;
      if (!(index in view.states)) view.states[index] = typeof initial === "function" ? (initial as () => T)() : initial;
      return [view.states[index] as T, (value: T) => { view.states[index] = value; }] as const;
    },
  };
});
vi.mock("../ui/dialog", () => ({ Dialog: ({ children, title }: { children: ReactNode; title: string }) => <section aria-label={title}>{children}</section> }));
vi.mock("../ui/button/button", () => ({ Button: ({ children, onClick }: ButtonHTMLAttributes<HTMLButtonElement>) => {
  if (onClick) view.buttons.set(renderToStaticMarkup(<>{children}</>), () => onClick({} as never));
  return <button>{children}</button>;
} }));

function Draft({ text }: { text?: string }) {
  useDraft({ route: "/people/$id", record: "person", form: "exit.report", initial: { note: text ?? "" }, text: text === undefined ? undefined : (value) => value.note });
  return null;
}
function render() {
  view.index = 0;
  view.buttons.clear();
  view.rendering = true;
  try { return renderToStaticMarkup(<ReAuth onCodeSignIn={view.navigate} />); }
  finally { view.rendering = false; }
}
const copyAction = () => [...view.buttons].find(([label]) => label.includes(t("idle.reauth.copy")))?.[1];
const writeText = vi.fn().mockResolvedValue(undefined);
beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  view.states = [];
  view.navigate.mockReset();
  view.logout.mockReset();
  vi.stubGlobal("location", { pathname: "/people/person", search: "?view=history", hash: "#report" });
  view.reason = "session_expired";
  writeText.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  vi.stubGlobal("sessionStorage", { getItem: () => null, removeItem: () => undefined });
});
afterEach(() => {
  view.cleanups.splice(0).forEach((cleanup) => cleanup());
  vi.unstubAllGlobals();
});

test.each([
  ["session_expired", "idle.reauth.expired"],
  ["session_passkey_reset", "idle.reauth.reset.bare"],
  ["session_deactivated", "idle.reauth.deactivated.bare"],
] as const)("%s without a mounted draft offers no copy action or receipt", (reason, message) => {
  view.reason = reason;
  const html = render();
  expect(copyAction()).toBeUndefined();
  expect(html).not.toContain(t("idle.reauth.copy"));
  expect(html).not.toContain(t("idle.reauth.copied"));
  expect(html).not.toContain("입력 내용을 복사한 뒤");
  expect(html).toContain(t(message));
  expect(writeText).not.toHaveBeenCalled();
});

test.each(["session_idle_expired", "session_expired", "session_passkey_reset", null])("whoever can sign in again (%s) finds the typing afterwards; nobody reads it before", (reason) => {
  view.reason = reason as string;
  renderToStaticMarkup(<Draft text="작성 중인 퇴직 경위" />);
  expect(render()).not.toContain("작성 중인 퇴직 경위");
  expect(copyAction()).toBeUndefined();
});

test("a form about somebody else gives a closed account nothing to take along", () => {
  view.reason = "session_deactivated";
  renderToStaticMarkup(<Draft />);
  expect(render()).toContain(t("idle.reauth.deactivated.bare"));
  expect(copyAction()).toBeUndefined();
});

test("a mounted form with empty draft text offers no copy action", () => {
  view.reason = "session_deactivated";
  renderToStaticMarkup(<Draft text="" />);
  render();
  expect(copyAction()).toBeUndefined();
});

test("a refused clipboard write offers the draft for manual copying without a success receipt", async () => {
  view.reason = "session_deactivated";
  renderToStaticMarkup(<Draft text="작성 중인 퇴직 경위" />);
  writeText.mockRejectedValueOnce(new Error("denied"));
  render();
  copyAction()!();
  await vi.waitFor(() => expect(render()).toContain(t("idle.reauth.copyFailed")));
  const html = render();
  expect(html).toContain("작성 중인 퇴직 경위</textarea>");
  expect(html).not.toContain(t("idle.reauth.copied"));
});

test.each(["session_deactivated", "tenant_inactive"])("%s with a mounted draft copies its text before showing a receipt", async (reason) => {
  view.reason = reason;
  renderToStaticMarkup(<Draft text="작성 중인 퇴직 경위" />);
  expect(render()).not.toContain(t("idle.reauth.copied"));
  copyAction()!();
  await vi.waitFor(() => expect(writeText).toHaveBeenCalledExactlyOnceWith("작성 중인 퇴직 경위"));
  expect(render()).toContain(t("idle.reauth.copied"));
});

test("a draft removed after rendering cannot copy an empty string or announce success", async () => {
  view.reason = "session_deactivated";
  renderToStaticMarkup(<Draft text="작성 중인 퇴직 경위" />);
  render();
  const copy = copyAction()!;
  syncDraftPrincipal(null);
  copy();
  await Promise.resolve();
  expect(writeText).not.toHaveBeenCalled();
  expect(render()).not.toContain(t("idle.reauth.copied"));
});


test("reset opens code sign-in with the interrupted URL and no logout", () => {
  view.reason = "session_passkey_reset";
  vi.stubGlobal("sessionStorage", { getItem: () => "kept", removeItem: () => undefined });
  renderToStaticMarkup(<Draft text="작성 중인 퇴직 경위" />);
  const html = render();
  expect(html).toContain(t("idle.reauth.reset"));
  const action = [...view.buttons].find(([label]) => label.includes(t("auth.login.submitCode")))?.[1];
  expect(action).toBeDefined();
  expect(html).not.toContain(t("idle.reauth.signIn"));
  const labels = [...view.buttons.keys()].join("|");
  expect(labels.indexOf(t("auth.login.submitCode"))).toBeLessThan(labels.indexOf(t("idle.reauth.signOut")));
  action!();
  expect(view.logout).not.toHaveBeenCalled();
  expect(view.navigate).toHaveBeenCalledOnce();
  expect(consentDestination()).toBe("/people/person?view=history#report");
});

test("deactivation offers neither sign-in method", () => {
  view.reason = "session_deactivated";
  const html = render();
  expect(html).not.toContain(t("idle.reauth.signIn"));
  expect(html).not.toContain(t("auth.login.submitCode"));
});
