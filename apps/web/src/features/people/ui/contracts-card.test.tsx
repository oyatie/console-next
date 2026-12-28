// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToReadableStream, renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { ContractsCard } from "./contracts-card";
import { ContractForm } from "./contract-form";

const reads = vi.hoisted(() => ({ list: {} as unknown }));
vi.mock("@tanstack/react-query", async (real) => ({ ...(await real<object>()), useQuery: () => ({ data: reads.list, isSuccess: true }) }));
vi.mock("../../../lib/react/query-state", () => ({ QueryState: ({ q, children }: { q: { data: unknown }; children: (data: unknown) => ReactNode }) => children(q.data) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: () => {} }) }));

beforeAll(() => loadCatalog("en"));
const row = { id: "c-1", kind: "OPEN_ENDED", start_date: "2026-01-02", end_date: null, weekly_minutes: 2400, in_force: true, created_at: "2026-01-02T00:00:00Z" } as const;
const paid = { ...row, wage_won: 3100000, pay_unit: "MONTHLY" } as const;
const card = (item: object) => {
  reads.list = { items: [item], pay_editable: true };
  return renderToStaticMarkup(<ContractsCard e={{ id: "e-1", name: "Synthetic employee" } as never} open={null} onOpen={() => {}} />);
};

test("a contract shows its wage, that none is set yet, or that this reader may not see it", () => {
  expect(card(paid)).toContain("3,100,000");
  expect(card({ ...row, pay_undetermined: true })).toContain(`<span class="chip chip--warn">${t("facts.pay.undetermined")}</span>`);
  expect(card({ ...row, pay_withheld: true })).toContain(t("facts.pay.withheld"));
  for (const item of [{ ...row, pay_undetermined: true }, { ...row, pay_withheld: true }]) expect(card(item)).not.toMatch(/NaN|undefined|>0/);
});

test("a wage the reader sees but may not change is shown beside the form, not asked for", () => {
  const form = (of: object, payClosed: boolean) => renderToStaticMarkup(<ContractForm employeeId="e-1" name="Synthetic employee" of={of as never} payClosed={payClosed} onClose={() => {}} onCorrect={() => {}} />);
  expect(form(paid, true)).toContain("3,100,000");
  expect(form(paid, true)).not.toContain('value="3,100,000"');
  expect(form(paid, false)).toContain('value="3,100,000"');
  expect(form({ ...row, pay_undetermined: true }, false)).not.toMatch(/value="(undefined|0)"/);
});

test("a first contract asks for no wage where the pay is on the staff record and not this reader's to change", async () => {
  const first = async (pay_editable: boolean) => {
    reads.list = { items: [], pay_editable };
    const page = await renderToReadableStream(<ContractsCard e={{ id: "e-1", name: "Synthetic employee" } as never} open={{ kind: "new" }} onOpen={() => {}} />);
    await page.allReady;
    return new Response(page).text();
  };
  expect(await first(false)).toContain(t("facts.contract.wage.kept"));
  expect(await first(false)).not.toContain(t("facts.contract.unit"));
  expect(await first(true)).toContain(t("facts.contract.unit"));
});
