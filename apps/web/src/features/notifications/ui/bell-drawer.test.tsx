// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleNotificationsBell } from "../../../shell/console/console-notifications-bell";
import { notificationsQuery, unreadCountQuery } from "../api";
import { BellDrawer } from "./bell-drawer";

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

test("ConsoleNotificationsBell renders unread count badge from notification query", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await client.fetchQuery({ ...unreadCountQuery(), queryFn: async () => ({ unread: 4 }) });
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ConsoleNotificationsBell />
    </QueryClientProvider>,
  );
  expect(html).toContain('id="console-notifications-bell"');
  expect(html).toContain(">4<");
  expect(html).toContain(t("notificationCenter.bellUnread", { count: 4 }));
});

test("BellDrawer renders unread notifications and links to the notification center", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await client.fetchQuery({
    ...notificationsQuery(true),
    queryFn: async () => ({
      items: [{
        id: "00000000-0000-0000-0000-000000000001",
        text: "Leave request approved",
        category: "leave",
        created_at: "2026-12-09T09:00:00Z",
        read_at: null,
        muted: false,
        delivery_state: "delivered",
        source_kind: "leave_request",
        source_id: "req-1",
      }],
      next_before: null,
      muted_unread: 0,
    }),
  });
  const html = await renderInRouter(client, () => <BellDrawer onClose={() => undefined} />);
  expect(html).toContain("Leave request approved");
  expect(html).toContain(t("notificationCenter.readAll"));
  expect(html).toContain(t("notificationCenter.openCenter"));
  expect(html).toContain('href="/notifications"');
});
