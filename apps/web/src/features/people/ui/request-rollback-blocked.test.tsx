// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError } from "../../../reference/authz/api";
import type { ChangeRequest } from "../api";
import { RequestPanelBody } from "./request-panel";

const { state } = vi.hoisted(() => ({ state: { error: undefined as unknown } }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("../../../lib/react/command", async importOriginal => ({
  ...await importOriginal<typeof import("../../../lib/react/command")>(),
  useCommand: () => ({ error: state.error, isPending: false, mutate: vi.fn(), reset: vi.fn() }),
}));
vi.mock("../api", async importOriginal => ({ ...await importOriginal<typeof import("../api")>(), mySub: () => "decider" }));
beforeAll(() => loadCatalog("ko"));

test("a refused rollback request names who holds it and by which record", () => {
  const blocker = { employee_id: "person-1", employee_number: "E-0042", employee_name: "Synthetic One", kind: "work_record", field: "payroll", record: "/people/person-1", since: "2026-10-01T03:00:00Z" };
  const request = {
    id: "request-1", kind: "IMPORT_ROLLBACK", subject_type: "DATA_IMPORT_RUN", subject_id: "run-1", status: "OPEN", requested_by: "requester",
    can_review: true, reason_code: "WRONG_FILE", created_at: "2026-10-01T02:00:00Z", payload: {},
  } as unknown as ChangeRequest;
  const panel = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RequestPanelBody r={request} onDecided={vi.fn()} /></QueryClientProvider>);
  expect(panel()).not.toContain("Synthetic One");
  state.error = new ApiError(409, "import_rollback_blocked", "blocked", [], undefined, true, [blocker] as never);
  const out = panel();
  expect(out).toContain(t("import.error.import_rollback_blocked"));
  expect(out).toContain("Synthetic One · E-0042");
  expect(out).toContain(`${t("importRollback.blocker.work_record")} · ${t("importRollback.work.payroll")}`);
});
