// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { patternsQuery } from "../api";
import { refusalText } from "../present";
import { PersonScheduleSheet } from "./person-schedule-sheet";

// The sheet is a layer over the page; drawn here as a marked box, so whatever the component puts in the page's flow shows.
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ open, title, children }: { open: boolean; title: string; children: ReactNode }) => (open ? <div data-layer={title}>{children}</div> : null),
}));

beforeAll(() => loadCatalog("ko"));

test("while its patterns are read, the person schedule sheet draws its wait inside the sheet, never in the page", () => {
  const client = new QueryClient();
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <PersonScheduleSheet target={{ kind: "PERSON", id: "person", name: "Person" }} onClose={() => {}} onAssigned={() => {}} />
    </QueryClientProvider>,
  );
  client.clear();
  expect(html).toMatch(new RegExp(`^<div data-layer="${t("attendanceSchedule.assign.title")}">.*</div>$`, "s"));
  expect(html).toContain('aria-busy="true"');
});

test("a refused patterns read is told in the attendance words, inside the sheet", () => {
  // A failed read stays failed on mount here (no retry), as it shows between the refusal and a retry.
  const client = new QueryClient({ defaultOptions: { queries: { retryOnMount: false } } });
  client.getQueryCache().build(client, patternsQuery()).setState({ status: "error", error: new ApiError(409, "regime_not_supported_yet", ""), fetchStatus: "idle" });
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <PersonScheduleSheet target={{ kind: "PERSON", id: "person", name: "Person" }} onClose={() => {}} onAssigned={() => {}} />
    </QueryClientProvider>,
  );
  client.clear();
  expect(html).toMatch(new RegExp(`^<div data-layer="${t("attendanceSchedule.assign.title")}">.*</div>$`, "s"));
  expect(html).toContain(refusalText("regime_not_supported_yet")!);
});
