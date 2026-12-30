// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError } from "../api";
import { RaiseExceptionSheet } from "./issues-console-sheets";

const sent = vi.hoisted(() => ({ run: undefined as unknown as (input: void, key: string) => unknown, raise: vi.fn(), error: null as unknown }));
vi.mock("../api", async original => ({ ...await original<object>(), raiseException: sent.raise }));
vi.mock("../../../lib/react/command", async original => ({
  ...await original<object>(),
  useCommand: (command: typeof sent) => {
    sent.run = command.run;
    return { isPending: false, error: sent.error, mutate: vi.fn() };
  },
}));
vi.mock("../../../ui/composer/composer", () => ({ Composer: (props: { notice?: ReactNode; children?: ReactNode }) => <>{props.notice}{props.children}</> }));
beforeAll(() => loadCatalog("ko"));

// The workplace the page is filtered by need not be the person's.
const sheet = () => renderToStaticMarkup(
  <QueryClientProvider client={new QueryClient()}>
    <RaiseExceptionSheet {...{ defaultBranchId: "wp-1" }} onClose={vi.fn()} />
  </QueryClientProvider>,
);

test("an issue names the person and the day, and leaves their workplace to the server", () => {
  sheet();
  void sent.run(undefined, "key");
  expect(Object.keys(sent.raise.mock.calls[0]![0] as object)).toEqual(["kind", "employee_id", "work_date", "detail"]);
});

test("a person nobody may raise an issue for that day is not called missing", () => {
  sent.error = new ApiError(404, "not_found", "");
  expect(sheet()).toContain(t("attendance.issues.notPlaced"));
  sent.error = new ApiError(409, "conflict", "");
  expect(sheet()).not.toContain(t("attendance.issues.notPlaced"));
});
