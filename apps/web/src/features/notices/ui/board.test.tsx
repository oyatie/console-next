// SPDX-License-Identifier: LicenseRef-Proprietary
// oxlint-disable react/forbid-elements -- The router mock keeps the row's link as the anchor a person opens.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { board } from "../api";
import { NoticeBoard } from "./board";

vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
  Link: ({ children, to, params }: { children: ReactNode; to: string; params: Record<string, string> }) => <a href={Object.entries(params).reduce((path, [k, v]) => path.replace(`$${k}`, v), to)}>{children}</a>,
}));

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console" as const,
}));

beforeAll(() => loadCatalog("ko"));

// A row opens its notice from the row, and its title is a link to it: the address a person can open in a new tab,
// copy or bookmark.
test("each notice's title links to the notice", async () => {
  const client = new QueryClient();
  await client.fetchQuery({ ...board(0, false), queryFn: async () => [{ id: "notice-1", title: "Synthetic notice", status: "PUBLISHED", category: "GENERAL", updated_at: "2026-11-30T09:00:00Z" }] });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><NoticeBoard /></QueryClientProvider>);
  expect(html).toMatch(/<a href="\/notices\/notice-1">Synthetic notice<\/a>/);
});
