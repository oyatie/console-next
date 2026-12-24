// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError, session } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { loadPack } from "../../experience/pack";
import { authzQuery, myAccessQuery } from "../../reference/authz/api";
import { activeSupportQuery } from "../../reference/support-access/api";
import { meQuery } from "../../features/account/api";
import { checklistQuery, modulesQuery } from "../../features/onboarding/api";
import { navigationRead } from "../../lib/query";
import { modules, screenAccess, token } from "../../../../../e2e/mock/fixtures";
import { ShellFrame, type ShellLayoutProps } from "./shell-frame";

const locationState = vi.hoisted(() => ({ pathname: "/account" }));
vi.mock("react", async original => ({
  ...(await original<typeof import("react")>()),
  useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot(),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
  Outlet: () => null,
  useNavigate: () => vi.fn(),
  useLocation: () => ({ pathname: locationState.pathname, search: {}, state: {} }),
  useRouterState: ({ select }: { select: (state: { status: string }) => unknown }) => select({ status: "idle" }),
  useRouter: () => ({
    routesByPath: Object.fromEntries(
      [
        ["/", "signed-in"],
        ["/requests", "signed-in"],
        ["/people/requests", "signed-in"],
        ["/approvals", "signed-in"],
        ["/people", { domain: "hr_basic", level: "view" }],
        ["/people/exits", { domain: "hr_basic", level: "view" }],
        ["/org", { domain: "org", level: "view" }],
        ["/audit/evidence", { servedCapability: "documents" }],
        ["/audit/findings", { servedCapability: "served_integrity_findings" }],
      ].map(([path, access]) => [path, { options: { staticData: { access } } }]),
    ),
  }),
  useMatches: ({ select }: { select: (matches: unknown[]) => unknown }) => select([{ staticData: { access: "signed-in" } }]),
}));
vi.mock("../theme", () => ({ useTheme: () => ["light", vi.fn()] }));
vi.mock("../session-recovery", () => ({ SessionRecovery: ({ children }: { children: ReactNode }) => children }));
vi.mock("../phase-band", () => ({ PhaseBand: ({ children }: { children: ReactNode }) => children }));
vi.mock("../../ui/live/change-notice", () => ({ ChangeNotice: () => null }));
vi.mock("../../ui/live/held-notice", () => ({ HeldNotice: () => null }));
vi.mock("../../auth/domain-notice", () => ({ DomainNotice: () => null }));
vi.mock("../../features/support-access/ui/support-access-status", () => ({
  ActiveSupportBanner: () => null,
  SupportAccessIndicator: () => null,
}));

beforeAll(() => loadCatalog("ko"));

test("ShellFrame sets self-service phoneNav only for linked non-admin employees on /account and default routes", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const seenPhoneNav: Array<string | undefined> = [];
  function CaptureLayout({ phoneHeader }: ShellLayoutProps) {
    seenPhoneNav.push(phoneHeader?.phoneNav);
    return <div>{phoneHeader?.phoneNav ?? "desk"}</div>;
  }
  try {
    session.set(token());
    await client.fetchQuery({ ...modulesQuery, queryFn: async () => modules.ready });
    await client.fetchQuery({ ...activeSupportQuery, queryFn: async () => ({ can_approve: false }) });
    await client.fetchQuery({ ...checklistQuery, queryFn: async () => ({ steps: [] }) });
    // The bar is decided only once the menu settles, which waits for the served destinations.
    await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [] }) });

    await client.fetchQuery({ ...myAccessQuery, staleTime: 0, queryFn: async () => ({ is_ops: false, entries: [] }) });
    await client.fetchQuery({
      ...navigationRead(meQuery),
      staleTime: 0,
      queryFn: async () => ({
        employee_link_status: "LINKED",
        display_name: "Ha-jun Yoon",
        tenant: { name: "Saeon Group", phase: "OPERATING" },
      }),
    });
    await client.fetchQuery({
      ...meQuery,
      staleTime: 0,
      queryFn: async () => ({
        employee_link_status: "LINKED",
        display_name: "Ha-jun Yoon",
        tenant: { name: "Saeon Group", phase: "OPERATING" },
      }),
    });
    for (const path of ["/account", "/account/privacy", "/"]) {
      locationState.pathname = path;
      renderToStaticMarkup(
        <QueryClientProvider client={client}>
          <ShellFrame layout={CaptureLayout} />
        </QueryClientProvider>,
      );
    }
    expect(seenPhoneNav.slice(-3)).toEqual(["self-service", "self-service", "self-service"]);

    await client.fetchQuery({ ...myAccessQuery, staleTime: 0, queryFn: async () => screenAccess("/people") });
    for (const path of ["/account", "/"]) {
      locationState.pathname = path;
      renderToStaticMarkup(
        <QueryClientProvider client={client}>
          <ShellFrame layout={CaptureLayout} />
        </QueryClientProvider>,
      );
    }
    expect(seenPhoneNav.slice(-2)).toEqual([undefined, undefined]);
  } finally {
    locationState.pathname = "/account";
    session.set(null);
    client.clear();
  }
});

test("the menu waits for the served destinations' first answer and draws once, with them among the others", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const seen: { state: ShellLayoutProps["navigationState"]; links: string[] }[] = [];
  function CaptureLayout({ navigationState, menu }: ShellLayoutProps) {
    seen.push({ state: navigationState, links: menu?.flatMap(hub => hub.links.map(link => link.to)) ?? [] });
    return null;
  }
  const render = () => renderToStaticMarkup(<QueryClientProvider client={client}><ShellFrame layout={CaptureLayout} /></QueryClientProvider>);
  try {
    session.set(token());
    locationState.pathname = "/people";
    await client.fetchQuery({ ...myAccessQuery, queryFn: async () => screenAccess("/people") });
    await client.fetchQuery({ ...modulesQuery, queryFn: async () => modules.ready });
    await client.fetchQuery({ ...activeSupportQuery, queryFn: async () => ({ can_approve: false }) });
    for (const read of [navigationRead(meQuery), meQuery]) {
      await client.fetchQuery({ ...read, queryFn: async () => ({ display_name: "Seoyeon Moon", tenant: { name: "Saeon Group", phase: "OPERATING" } }) });
    }
    // Operating, so the shell asks which served destinations this build mounts; that answer is out.
    render();
    expect(seen.at(-1)).toEqual({ state: "loading", links: [] });
    // Unboarded /audit/findings stays dark by default even when the server reports served_integrity_findings.
    await client.fetchQuery({ ...authzQuery, staleTime: 0, queryFn: async () => ({ capabilities: [{ feature: "served_integrity_findings", permission: "full" }] }) });
    render();
    expect(seen.at(-1)).toEqual({ state: "ready", links: ["/", "/people", "/approvals"] });
    // Active served destinations (such as org-wide documents / evidence vault) appear once answered.
    await client.fetchQuery({ ...authzQuery, staleTime: 0, queryFn: async () => ({ capabilities: [{ feature: "documents", org_wide: true, permission: "full" }] }) });
    render();
    expect(seen.at(-1)).toEqual({ state: "ready", links: ["/", "/people", "/approvals", "/audit/evidence"] });
  } finally {
    locationState.pathname = "/account";
    session.set(null);
    client.clear();
  }
});

test("ConsoleShell renders distinct sub-route tab titles for /people/exits", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const origDocument = globalThis.document;
  try {
    session.set(token());
    await client.fetchQuery({ ...myAccessQuery, queryFn: async () => screenAccess("/people") });
    await client.fetchQuery({ ...modulesQuery, queryFn: async () => modules.ready });
    await client.fetchQuery({ ...activeSupportQuery, queryFn: async () => ({ can_approve: false }) });
    await client.fetchQuery({ ...checklistQuery, queryFn: async () => ({ steps: [] }) });
    // The rail's read of the reader fills the shell's own, as the app's does.
    for (const read of [navigationRead(meQuery), meQuery]) {
      await client.fetchQuery({ ...read, queryFn: async () => ({ display_name: "Seoyeon Moon", tenant: { name: "Saeon Group", phase: "OPERATING" } }) });
    }

    vi.stubGlobal("document", { documentElement: { dataset: { experience: "console" } } });
    const ConsolePack = (await loadPack()).default;
    vi.unstubAllGlobals();

    locationState.pathname = "/people/exits";
    const exitsHtml = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <ConsolePack>
          <h1>{t("shellRoutes.peopleExits")}</h1>
        </ConsolePack>
      </QueryClientProvider>,
    );
    const exitsTabs = exitsHtml.split(`aria-label="${t("shell.tabs.label")}"`)[1]?.split("</nav>")[0] ?? "";
    expect(exitsTabs).toContain(t("shellRoutes.peopleExits"));
    expect(exitsTabs).not.toContain(`>${t("shell.link.people")}<`);
  } finally {
    locationState.pathname = "/account";
    vi.stubGlobal("document", origDocument);
    session.set(null);
    client.clear();
  }
});

test("the Console bar holds its search for the reader's first answer only, not while a failed read is asked again", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  const origDocument = globalThis.document;
  try {
    session.set(token());
    await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: true, entries: [] }) });
    await client.fetchQuery({ ...modulesQuery, queryFn: async () => modules.ready });
    await client.fetchQuery({ ...activeSupportQuery, queryFn: async () => ({ can_approve: false }) });
    vi.stubGlobal("document", { documentElement: { dataset: { experience: "console" } } });
    const ConsolePack = (await loadPack()).default;
    vi.unstubAllGlobals();
    const bar = () => renderToStaticMarkup(<QueryClientProvider client={client}><ConsolePack><h1>{t("app.name")}</h1></ConsolePack></QueryClientProvider>)
      .match(/<header[^>]*data-surface="chrome"[\s\S]*?<\/header>/)![0];
    const ask = (queryFn: () => Promise<never>) => client.fetchQuery({ ...meQuery, staleTime: 0, queryFn });
    // The first answer is out: the bar holds what its arrival would push.
    void ask(() => new Promise(() => {})).catch(() => undefined);
    expect(bar()).not.toContain(t("shell.jumpLabel"));
    // It failed, and every navigation asks again: the bar keeps its search, and the focus on it, while that is out.
    await client.cancelQueries({ ...meQuery, exact: true });
    await ask(async () => { throw new ApiError(503, "unavailable", "", []); }).catch(() => undefined);
    expect(bar()).toContain(t("shell.jumpLabel"));
    void ask(() => new Promise(() => {})).catch(() => undefined);
    expect(client.getQueryCache().find({ ...meQuery, exact: true })!.state).toMatchObject({ status: "pending", fetchStatus: "fetching" });
    expect(bar()).toContain(t("shell.jumpLabel"));
  } finally {
    vi.stubGlobal("document", origDocument);
    session.set(null);
    client.clear();
  }
});

test.each(["already settled", "still pending"])("the rail finishes its identity read when its replacement is %s", async timing => {
  const client = new QueryClient();
  const original = Promise.withResolvers<string>();
  const replacement = Promise.withResolvers<string>();
  const read = vi.fn().mockReturnValueOnce(original.promise).mockReturnValue(replacement.promise);
  const shared = vi.spyOn(client, "fetchQuery");
  try {
    renderToStaticMarkup(<QueryClientProvider client={client}><ShellFrame layout={() => null} /></QueryClientProvider>);
    await client.fetchQuery({ ...meQuery, queryFn: async () => "previous" });
    shared.mockClear();
    const identity = client.fetchQuery({ ...meQuery, queryFn: read });
    const rail = client.getQueryCache().find({ ...navigationRead(meQuery), exact: true })!;
    const snapshot = rail.fetch();
    const refreshing = client.refetchQueries({ ...meQuery, exact: true });
    if (timing === "still pending") await vi.waitFor(() => expect(shared).toHaveBeenCalledTimes(3));
    replacement.resolve("current");
    original.resolve("previous");
    await Promise.all([identity, refreshing]);
    await expect(snapshot).resolves.toBe("current");
    expect(rail.state.fetchStatus).toBe("idle");
    expect(read).toHaveBeenCalledTimes(2);
  } finally {
    client.clear();
  }
});
