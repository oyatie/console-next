// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { RaiseExceptionSheet } from "./issues-console-sheets";

const sent = vi.hoisted(() => ({ run: undefined as unknown as (input: void, key: string) => unknown, raise: vi.fn() }));
vi.mock("../api", async original => ({ ...await original<object>(), raiseException: sent.raise }));
vi.mock("../../../lib/react/command", async original => ({
  ...await original<object>(),
  useCommand: (command: typeof sent) => {
    sent.run = command.run;
    return { isPending: false, error: null, mutate: vi.fn() };
  },
}));

test("an issue names the person and the day, and leaves their workplace to the server", () => {
  // The workplace the page is filtered by need not be the person's.
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RaiseExceptionSheet {...{ defaultBranchId: "wp-1" }} onClose={vi.fn()} />
    </QueryClientProvider>,
  );
  void sent.run(undefined, "key");
  expect(Object.keys(sent.raise.mock.calls[0]![0] as object)).toEqual(["kind", "employee_id", "work_date", "detail"]);
});
