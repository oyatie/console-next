// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleNotificationsBell } from "../../../shell/console/console-notifications-bell";
import { notificationsQuery, todoAssigneesQuery, todoRequestsQuery, todosQuery, unreadCountQuery } from "../api";
import { BellDrawer } from "./bell-drawer";
import { BellTodosTab } from "./bell-todos-tab";

beforeAll(() => loadCatalog("en"));

async function renderInRouter(client: QueryClient, render: () => ReturnType<typeof BellDrawer>) {
  const root = createRootRoute();
  const page = createRoute({ getParentRoute: () => root, path: "/", component: render });
  const router = createRouter({
    routeTree: root.addChildren([page]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test("ConsoleNotificationsBell renders id, accessible unread label, and hidden numeric badge", async () => {
  const client = new QueryClient();
  await client.fetchQuery({ ...unreadCountQuery(), queryFn: async () => ({ unread: 4 }) });
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ConsoleNotificationsBell />
    </QueryClientProvider>,
  );
  expect(html).toContain('id="console-notifications-bell"');
  expect(html).toContain(`aria-label="${t("notificationCenter.bellUnread", { count: 4 })}"`);
  expect(html).toContain('aria-hidden="true">4</bdi>');
});

test("BellDrawer displays unread in-app notifications with mark-read controls and center link", async () => {
  const client = new QueryClient();
  await client.fetchQuery({
    ...notificationsQuery(true),
    queryFn: async () => ({
      items: [{
        id: "00000000-0000-0000-0000-000000000001",
        category: "leave",
        kind: "info",
        text: "Leave request awaiting review",
        link: { type: "screen" as const, screen: "approvals" },
        unread: true,
        muted: false,
        read_at: null,
        created_at: "2026-12-09T09:00:00Z",
      }],
      next_cursor: null,
    }),
  });
  const html = await renderInRouter(client, () => <BellDrawer onClose={() => {}} />);
  expect(html).toContain("Leave request awaiting review");
  expect(html).toContain(t("notificationCenter.markRead"));
  expect(html).toContain(t("notificationCenter.readAll"));
  expect(html).toContain('href="/notifications"');
});

test("BellTodosTab renders personal to-dos, ask-a-colleague composer, and sent requests", async () => {
  const client = new QueryClient();
  await client.fetchQuery({
    ...todosQuery(),
    queryFn: async () => ({
      items: [{
        id: "00000000-0000-0000-0000-000000000010",
        owner_user_id: "00000000-0000-0000-0000-000000000002",
        text: "Verify onboarding checklist",
        scopes: [],
        links: [],
        done: false,
        created_at: "2026-12-09T08:00:00Z",
        updated_at: "2026-12-09T08:00:00Z",
        done_at: null,
      }],
    }),
  });
  await client.fetchQuery({
    ...todoAssigneesQuery(),
    queryFn: async () => ({
      items: [{ account_id: "00000000-0000-0000-0000-000000000003", display_name: "Mina Park" }],
    }),
  });
  await client.fetchQuery({
    ...todoRequestsQuery(),
    queryFn: async () => ({
      items: [{
        id: "00000000-0000-0000-0000-000000000011",
        owner_user_id: "00000000-0000-0000-0000-000000000003",
        assigned_by_user_id: "00000000-0000-0000-0000-000000000002",
        text: "Share updated org chart",
        scopes: [],
        links: [],
        done: false,
        due_on: "2026-12-12",
        created_at: "2026-12-09T08:30:00Z",
        updated_at: "2026-12-09T08:30:00Z",
        done_at: null,
      }],
    }),
  });
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <BellTodosTab />
    </QueryClientProvider>,
  );
  expect(html).toContain("Verify onboarding checklist");
  expect(html).toContain("Mina Park");
  expect(html).toContain("Share updated org chart");
  expect(html).toContain(t("notificationCenter.sendRequest"));
  expect(html).toContain(t("notificationCenter.withdraw"));
});
