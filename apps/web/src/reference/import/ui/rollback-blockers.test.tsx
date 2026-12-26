// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { RollbackBlockers } from "./rollback-blockers";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

const held = { employee_id: "person-1", employee_number: "E-0042", employee_name: "Synthetic One", kind: "work_record" as const, record: "/people/person-1", since: "2026-10-01T03:00:00Z" };

test("later work names the person and which work it is", () => {
  const blockers = (["order", "exit", "attendance", "payroll", "leave"] as const).map((field) => ({ ...held, field }));
  const out = renderToStaticMarkup(<RollbackBlockers blockers={blockers} />);
  expect(out.split("Synthetic One · E-0042")).toHaveLength(blockers.length + 1);
  for (const { field } of blockers) expect(out).toContain(`${t("importRollback.blocker.work_record")} · ${t(`importRollback.work.${field}`)}`);
});

test("somebody without a number is named, and only somebody no read finds any more shows an id", () => {
  const out = (person: Partial<typeof held> | { employee_number: null; employee_name?: null }) => renderToStaticMarkup(<RollbackBlockers blockers={[{ ...held, field: "exit", ...person } as never]} />);
  expect(out({ employee_number: null })).toContain("<span>Synthetic One</span>");
  expect(out({ employee_number: null, employee_name: null })).toContain("<span>person-1</span>");
});
