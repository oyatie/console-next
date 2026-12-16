// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider, QueryObserver } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { read } from "../../../lib/query";
import { drawsReceipt, useStructureCommands, type Commands } from "./use-structure-commands";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
vi.mock("../../../reference/org/api", async (original) => ({ ...await original<typeof import("../../../reference/org/api")>(), governed: vi.fn(async () => ({ id: "change", code: "change-code", sent: "sent", status: "APPROVED" })), inlineUnitBody: vi.fn(), changeReceipt: vi.fn(() => "scheduled") }));
vi.mock("../../../reference/org/ui/use-change-note", () => ({ noteChange: vi.fn() }));
vi.mock("../api", async (original) => ({ ...await original<typeof import("../api")>(), applyBatch: vi.fn(async () => ({ batch_id: "batch", units: [] })) }));
const said = vi.hoisted(() => [] as string[]);
vi.mock("../../../lib/react/announce", async (original) => ({ ...await original<typeof import("../../../lib/react/announce")>(), announce: (message: string) => void said.push(message) }));

test("an inline scheduled change refreshes the toolbar's scheduled count", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  const reread = vi.fn(async () => ({ items: [], total: 1 }));
  const scheduled = new QueryObserver(client, {
    ...read("/api/v1/org-changes", reread),
    initialData: { items: [], total: 0 },
    staleTime: Infinity,
  });
  const unsubscribe = scheduled.subscribe(() => undefined);
  let command!: Commands;
  function Probe({ collect }: { collect: (value: Commands) => void }) { collect(useStructureCommands()); return null; }
  renderToStaticMarkup(<QueryClientProvider client={client}><Probe collect={(value) => { command = value; }} /></QueryClientProvider>);
  try {
    command.propose({ kind: "create", parentUnitId: "parent", name: "unit", effectiveDate: "2026-12-01", reason: "Growth", submit: true });
    await vi.waitFor(() => expect(reread).toHaveBeenCalledOnce());
    expect(scheduled.getCurrentResult().data?.total).toBe(1);
  } finally {
    unsubscribe();
    client.clear();
  }
});

test.each([
  { view: "the chart or the outline, whose receipt is the live region", receipt: true, said: [] },
  { view: "the list, which shows no receipt", receipt: false, said: ["deleted"] },
])("a setup change is announced once: not again in $view", async ({ receipt, said: expected }) => {
  said.length = 0;
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  let command!: Commands;
  function Probe({ collect }: { collect: (value: Commands) => void }) { collect(useStructureCommands(false, receipt)); return null; }
  renderToStaticMarkup(<QueryClientProvider client={client}><Probe collect={(value) => { command = value; }} /></QueryClientProvider>);
  try {
    const done = vi.fn();
    command.apply({ ops: [], message: "deleted", onDone: done });
    await vi.waitFor(() => expect(done).toHaveBeenCalledOnce());
    expect(said).toEqual(expected);
  } finally {
    client.clear();
  }
});

test.each([
  { view: undefined, find: "", picked: 1, drawn: true },
  { view: "outline", find: "Sales", picked: 3, drawn: true },
  { view: "list", find: "", picked: 0, drawn: false },
  { view: "chart", find: "Sales", picked: 0, drawn: false },
  { view: "chart", find: "", picked: 2, drawn: false },
])("the $view view with find \"$find\" and $picked picked draws the receipt: $drawn", ({ view, find, picked, drawn }) => {
  expect(drawsReceipt(view, find, picked)).toBe(drawn);
});
