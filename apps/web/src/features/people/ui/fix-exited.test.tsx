// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { correctionFieldLabel, correctionValueText } from "./correction-ledger-format";
import { FixMulti } from "./fix-multi";
import type { Card } from "./use-card";
import { draftText, toChange } from "./use-fix-draft";

const reads = vi.hoisted(() => ({ cases: [] as { status: string }[] }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: reads.cases }, isPending: false }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ children }: { children: ReactNode }) => <section>{children}</section> }));
vi.mock("./fix-value", () => ({ FixValue: ({ field }: { field: string }) => <span data-field={field} /> }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { reads.cases = []; });

const person = (status: string) => ({
  e: { id: "emp-1", name: "Sample Person", employee_number: "E-1", hire_date: "2024-01-01", exit_date: "2026-10-31", status },
  d: { classification: {}, employment: null },
  register: { data: { exit_reason_code: "PERSONAL", exit_reason_label: "Own wish" } },
  facts: { data: undefined }, personal: { data: undefined }, title: () => undefined,
  place: { entity: "Example Corp", workplace: null, path: [] },
}) as unknown as Card;
const noop = () => undefined;
const sheet = (status: string) => renderToStaticMarkup(<FixMulti c={person(status)} onClose={noop} onDone={noop} onAct={noop} onExitCase={noop} />);
const offered = (html: string) => ["exit_date", "exit_reason"].filter((field) => html.includes(`data-field="${field}"`));

test("the last day and the reason of someone who left are corrected on their record", () => {
  for (const status of ["REJECTED", "CANCELLED"]) {
    reads.cases = [{ status }];
    const html = sheet("EXITED");
    expect(offered(html), status).toEqual(["exit_date", "exit_reason"]);
    expect(html).toContain("Own wish");
    expect(html, "nobody who left is transferred").not.toContain(t("empFix.multi.toTransfer"));
  }
  expect(toChange("exit_date", "2026.10.30", person("EXITED"))).toEqual({ exit_date: "2026-10-30" });
  expect(toChange("exit_date", "2026-10-31", person("EXITED")), "the day on record").toBeNull();
});

test("an exit case keeps its day and reason, and the sheet leads there", () => {
  reads.cases = [{ status: "SUBMITTED" }];
  const html = sheet("EXITED");
  expect(offered(html)).toEqual([]);
  expect(html).toContain(t("empFix.multi.exitCase"));
  expect(html).toContain(t("person.exit.open"));
});

test("somebody employed has no last day to correct", () => {
  const html = sheet("ACTIVE");
  expect(offered(html)).toEqual([]);
  expect(html).toContain(t("empFix.multi.toTransfer"));
});

test("a corrected reason reads in words, in the sheet and in the history", () => {
  const words = t("reason.exit_reason.PERSONAL");
  expect(draftText("exit_reason", "PERSONAL", person("EXITED"))).toBe(words);
  expect([correctionFieldLabel("exit_reason"), correctionValueText("exit_reason", "PERSONAL")]).toEqual([t("exit.field.reason"), words]);
});
