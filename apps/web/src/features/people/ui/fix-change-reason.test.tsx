// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { FixChange } from "./fix-change";
import type { Card } from "./use-card";

// One promotion reason on file, so the reason chips would draw wherever they are asked.
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [{ code: "REGULAR_PROMOTION", system: true, active: true, requires_note: false }] }, isPending: false }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn() }) }));
vi.mock("./catalog-picker", () => ({ CatalogPicker: () => null }));
vi.mock("./use-fix-draft", () => ({ currentOf: () => ({ text: "-" }), useCatalogPending: () => false }));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children }: { children: ReactNode }) => <section>{children}</section>,
}));
beforeAll(() => loadCatalog("ko"));

const card = (setup: boolean) => ({
  e: { id: "emp-1", name: "Sample Person", employee_number: "E-1", hire_date: "2024-01-01", position: null },
  d: { classification: {}, employment: { employment_type: "REGULAR" } },
  events: { data: { items: [] } },
  title: () => undefined,
  setup,
}) as unknown as Card;
const noop = () => undefined;
const change = (setup: boolean, field: "title" | "employment_type" | "grade", act: "APPOINT" | "EMPLOYMENT_TYPE_CHANGE" | "PROMOTE") =>
  renderToStaticMarkup(<FixChange c={card(setup)} field={field} act={act} onClose={noop} onDone={noop} onCorrect={noop} />);
const whenOf = (html: string) => html.slice(html.indexOf('id="chg-when"'), html.indexOf("</div></div>", html.indexOf('id="chg-when"')));

test("after go-live a job-title or employment-type change asks the reason the server records", () => {
  expect(change(false, "title", "APPOINT")).toContain(t("lifecycle.reason"));
  expect(change(false, "employment_type", "EMPLOYMENT_TYPE_CHANGE")).toContain(t("lifecycle.reason"));
});

test("in setup the change asks no reason: the server records its own", () => {
  expect(change(true, "title", "APPOINT")).not.toContain(t("lifecycle.reason"));
  expect(change(true, "employment_type", "EMPLOYMENT_TYPE_CHANGE")).not.toContain(t("lifecycle.reason"));
});

test("in setup a dated change starts today and asks no reason", () => {
  const html = change(true, "grade", "PROMOTE");
  expect(whenOf(html)).toContain("checked");
  expect(html).not.toContain(t("empFix.change.why"));
});

test("after go-live the date and the reason are chosen, nothing preselected", () => {
  const html = change(false, "grade", "PROMOTE");
  expect(whenOf(html)).not.toContain("checked");
  expect(html).toContain(t("empFix.change.why"));
});
