// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { ExitCaseListContent } from "./exit-list";

vi.mock("../../../experience/dom", async original => {
  const dom = await original<typeof import("../../../experience/dom")>();
  return { ...dom, useActiveExperienceId: () => "console" };
});

beforeAll(() => loadCatalog("ko"));

test("Console holds each status count's place while the counts read is out, so the search beside them stays put", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const root = createRootRoute({ component: () => <ExitCaseListContent onStatus={() => {}} /> });
  const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ["/"] }) });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  client.clear();
  const segments = html.match(/<button[^>]*aria-pressed="(?:true|false)"[^>]*>.*?<\/button>/g) ?? [];
  expect(segments.length).toBeGreaterThan(1);
  for (const segment of segments) expect(segment).toMatch(/<span class="btn__count"[^>]*><\/span><\/button>$/);
});
