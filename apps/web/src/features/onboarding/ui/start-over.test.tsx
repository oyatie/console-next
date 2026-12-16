// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { StartOver, StartOverDialog } from "./start-over";

const counts = { runs: 1, people: 4, legal_entities: 3, workplaces: 3, departments: 2 };
let view: unknown = { counts, job: null };
let reads = 0;
vi.mock("@tanstack/react-query", () => ({
  useQuery: () => {
    reads++;
    return { data: view, isSuccess: true, isPending: false, isError: false, fetchStatus: "idle", status: "success" };
  },
  useQueryClient: () => ({}),
}));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../lib/react/query-state", () => ({ QueryState: ({ q, children }: { q: { data: unknown }; children: (d: unknown) => ReactNode }) => <>{children(q.data)}</> }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ title, children }: { title: string; children: ReactNode }) => <section aria-label={title}>{children}</section> }));
beforeAll(() => loadCatalog("ko"));

const dialog = () => renderToStaticMarkup(<StartOverDialog onClose={() => undefined} />);

test("the home's button reads nothing until the dialog opens", () => {
  reads = 0;
  const html = renderToStaticMarkup(<StartOver />);
  expect(html).toContain(t("setup.startOver.open"));
  expect(reads).toBe(0);
});

test("one dialog names what goes and what stays, with one destructive button and nothing to type", () => {
  view = { counts, job: null };
  const html = dialog();
  for (const line of [
    t("setup.startOver.runs", { count: 1 }),
    t("setup.startOver.people", { count: 4 }),
    t("setup.startOver.structure", { entities: 3, workplaces: 3, departments: 2 }),
    t("setup.startOver.kept"),
  ]) expect(html).toContain(line);
  expect(html.match(/btn--danger/g)).toHaveLength(1);
  expect(html).not.toContain("<input");
});

test("a running job shows its progress in place of the button", () => {
  const job = { id: "j-1", state: "queued", counts, progress: { ...counts, runs: 1, people: 2 }, error: null, requested_at: "2026-12-16T00:00:00Z", finished_at: null };
  view = { counts, job };
  const html = dialog();
  expect(html).toContain(t("setup.startOver.running", { runs: 1, runsTotal: 1, people: 2, peopleTotal: 4 }));
  expect(html).not.toContain("btn--danger");
});
