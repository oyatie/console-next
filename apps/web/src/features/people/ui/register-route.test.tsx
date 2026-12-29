// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { PeopleRoute } from "./people-route";

const state = vi.hoisted(() => ({ tab: undefined as string | undefined, pending: false, failed: false, allowed: false, sheet: true, scope: "TENANT", desktop: false }));
vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useChildMatches: () => state.sheet ? [{}] : [],
  useLocation: () => ({ search: { tab: state.tab } }),
  Outlet: () => state.sheet ? <section aria-label="Registration form" /> : null,
}));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({
  isPending: state.pending, isSuccess: !state.pending && !state.failed, isError: state.failed,
  error: state.failed ? new TypeError("offline") : null, refetch: vi.fn(),
  data: state.pending || state.failed ? undefined : { is_ops: false, entries: state.allowed ? [{ domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: state.scope } }] : [] },
}) }));
vi.mock("../../../lib/react/denied", () => ({ Denied: () => <section aria-label="Access refused" /> }));
vi.mock("../../../lib/react/use-desktop", () => ({ useIsDesktop: () => state.desktop }));
vi.mock("../People", () => ({ People: () => <section aria-label="Roster" /> }));
vi.mock("./register-toast", () => ({ RegisterToast: ({ away }: { away?: boolean }) => <section aria-label={away ? "Receipt away" : "Receipt"} /> }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { state.tab = undefined; state.pending = false; state.failed = false; state.allowed = false; state.sheet = true; state.scope = "TENANT"; state.desktop = false; });

test("a registration refusal replaces both the sheet and the roster", () => {
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain('aria-label="Access refused"');
  expect(html).not.toContain('aria-label="Registration form"');
  expect(html).not.toContain('aria-label="Roster"');
});

test("registration waits for authorization before presenting the form", () => {
  state.pending = true;
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain('aria-busy="true"');
  expect(html).not.toContain('aria-label="Registration form"');
  expect(html).not.toContain('aria-label="Access refused"');
});

test("an unavailable grant read offers retry before presenting the form", () => {
  state.failed = true;
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain(t("common.loadFailed.title"));
  expect(html).toContain(t("common.retry"));
  expect(html).not.toContain('aria-label="Registration form"');
});

test("a tenant edit grant permits both the roster and registration", () => {
  state.allowed = true;
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain('aria-label="Registration form"');
  expect(html).toContain('aria-label="Roster"');
});

test("on a desktop the registration is a page of its own, without the roster under it", () => {
  state.allowed = true;
  state.desktop = true;
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain('aria-label="Registration form"');
  expect(html).not.toContain('aria-label="Roster"');
});

// The server places a scoped registration inside the grant's scope, so the form opens for it.
test("an edit grant over one legal entity opens the registration form", () => {
  state.allowed = true;
  state.scope = "LEGAL_ENTITY";
  const html = renderToStaticMarkup(<PeopleRoute />);
  expect(html).toContain('aria-label="Registration form"');
  expect(html).not.toContain('aria-label="Access refused"');
});

test.each([false, true])("the roster alone does not require a registration grant (desktop: %s)", (desktop) => {
  state.sheet = false;
  state.desktop = desktop;
  expect(renderToStaticMarkup(<PeopleRoute />)).toContain('aria-label="Roster"');
});

test("the last registration's receipt gives way once the reader goes on from the roster to another tab", () => {
  state.sheet = false;
  expect(renderToStaticMarkup(<PeopleRoute />)).toContain('aria-label="Receipt"');
  state.tab = "appointments";
  expect(renderToStaticMarkup(<PeopleRoute />)).toContain('aria-label="Receipt away"');
});
