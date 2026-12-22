// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleNotificationsBell } from "../../../shell/console/console-notifications-bell";
import { notificationsQuery, unreadCountQuery } from "../api";
import { BellDrawer } from "./bell-drawer";

const toggleState = vi.hoisted(() => ({ notificationCenter: false }));

vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => (name === "notification-center" ? toggleState.notificationCenter : false),
}));

beforeAll(() => loadCatalog("en"));
beforeEach(() => {
  toggleState.notificationCenter = false;
});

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

test("BellDrawer hides notification center link when only notifications-bell is released", async () => {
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
      }, {
        id: "00000000-0000-0000-0000-000000000002",
        text: "platform_request.updated.v1",
        category: "platform.request.update",
        created_at: "2026-12-09T09:01:00Z",
        read_at: null,
        muted: false,
        delivery_state: "delivered",
        source_kind: "screen",
        source_id: "account",
      }],
      next_before: null,
      muted_unread: 0,
    }),
  });
  const withoutCenter = await renderInRouter(client, () => <BellDrawer onClose={() => undefined} />);
  expect(withoutCenter).toContain("Leave request approved");
  expect(withoutCenter).toContain(t("notificationCenter.template.platform_request.updated.v1"));
  expect(withoutCenter).toContain(t("cases.title"));
  expect(withoutCenter).not.toContain("platform_request.updated.v1");
  expect(withoutCenter).not.toContain("platform.request.update");
  expect(withoutCenter).toContain(t("notificationCenter.readAll"));
  expect(withoutCenter).not.toContain(t("notificationCenter.openCenter"));
  expect(withoutCenter).not.toContain('href="/notifications"');

  toggleState.notificationCenter = true;
  const withCenter = await renderInRouter(client, () => <BellDrawer onClose={() => undefined} />);
  expect(withCenter).toContain(t("notificationCenter.openCenter"));
  expect(withCenter).toContain('href="/notifications"');
});
