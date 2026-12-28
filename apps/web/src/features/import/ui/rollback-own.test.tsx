// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { ImportRun, RollbackPreview } from "../api";
import { Execute, Restored } from "./rollback-panel";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("@tanstack/react-query", async (actual) => ({ ...(await actual<object>()), useQuery: () => ({ data: { items: [] } }) }));
vi.mock("../../../lib/react/command", async (actual) => ({ ...(await actual<object>()), useCommand: () => ({ isPending: false, error: null }) }));
beforeAll(() => loadCatalog("ko"));

const row = { employee_id: "e1", employee_number: "S-1", inserted: false, fields: [{ field: "position", current: "Manager", before: "Assistant" }], effects: ["ledger", "register_fact"] };

test("the own line of whoever undoes an import is named as left to somebody else", () => {
  const own = renderToStaticMarkup(<Restored row={row} own />);
  expect(own).toContain(t("importChanges.ownRecord"));
  expect(own).toContain(t("import.rows.change", { field: t("import.target.position"), before: "Manager", after: "Assistant" }));
  expect(renderToStaticMarkup(<Restored row={row} />)).not.toContain(t("importChanges.ownRecord"));
});

test("an import of one's own line alone offers nothing to press and no count of nobody", () => {
  const plan = (rows: RollbackPreview["rows"], allowed: string[]) => ({ mode: "SETUP", basis: "DIRECT", rows, own_rows: [row], blockers: [], allowed }) as unknown as RollbackPreview;
  const card = (p: RollbackPreview) => renderToStaticMarkup(<Execute run={{ id: "r1" } as ImportRun} plan={p} onChanged={() => {}} onAnswered={() => {}} />);
  const alone = card(plan([], []));
  expect(alone).toContain(t("importChanges.ownRecord"));
  expect(alone).not.toContain("<button");
  expect(alone).not.toContain("<h3");
  const beside = card(plan([{ ...row, employee_id: "e2", employee_number: "S-2" }], ["rollback"]));
  expect(beside).toContain(t("importRollback.execute"));
  expect(beside).toContain(t("importRollback.counts", { inserted: 0, updated: 1 }));
});
