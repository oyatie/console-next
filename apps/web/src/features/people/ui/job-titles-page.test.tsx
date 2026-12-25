// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { jobTitlesQuery } from "../api";
import { JobTitlesPage } from "./job-titles-page";

const commands = vi.hoisted(() => [] as { settle?: unknown }[]);
vi.mock("../../../lib/react/command", async (original) => {
  const actual = await original<typeof import("../../../lib/react/command")>();
  return { ...actual, useCommand: (opts: Parameters<typeof actual.useCommand>[0]) => (commands.push(opts), actual.useCommand(opts)) };
});

beforeAll(() => loadCatalog("ko"));

// A new ranked title lands above existing rows: the status waits for the re-read list, so rows never move under it.
test("adding and switching a job title report only once the list has re-read", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  await client.prefetchQuery({ ...jobTitlesQuery, queryFn: async () => ({ can_manage: true, items: [{ id: "jt-1", kind: "TITLE", label: "Lead", grade_rank: 10, active: true }] }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/people/job-titles"] }) });
  renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><JobTitlesPage /></QueryClientProvider></RouterContextProvider>);
  // Add, the row's switch, and the one-by-one and all-at-once accepts of the two lists still offered suggestions (grade, position).
  expect(commands).toHaveLength(2 + 2 * 2);
  for (const command of commands) expect(command.settle).toBe(true);
});
