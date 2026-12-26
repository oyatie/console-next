// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
// oxlint-disable-next-line no-restricted-imports -- A busy period is a transport refusal.
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { FirstSchedule } from "./first-schedule";

vi.mock("@tanstack/react-router", () => ({ Link: () => null }));
vi.mock("../../../lib/react/command", async original => ({ ...await original<typeof import("../../../lib/react/command")>(),
  useCommand: () => ({ isPending: false, error: new ApiError(503, "period_busy", "busy"), mutate: vi.fn() }) }));
beforeAll(() => loadCatalog("ko"));

test("a busy period does not call the standard week unsaved: its pattern, or some of the legal entities, may be saved", () => {
  const shown = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><FirstSchedule month="2026-10" onDone={() => {}} /></QueryClientProvider>);
  expect(shown).toContain(t("attendance.firstRun.standard.busy"));
  expect(shown).not.toContain(t("common.failed.code.period_busy"));
});
