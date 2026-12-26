// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { FixCorrect } from "./fix-correct";
import { FixMulti } from "./fix-multi";
import { FixRevise } from "./fix-revise";
import type { Card } from "./use-card";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: undefined, isPending: false }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn() }) }));
vi.mock("../../../ui/composer/composer", () => ({
  Composer: ({ children, consequence }: { children: ReactNode; consequence: ReactNode }) => <section>{children}<footer>{consequence}</footer></section>,
}));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ children, title }: { children: ReactNode; title: ReactNode }) => <section><h2>{title}</h2>{children}</section>,
}));
beforeAll(() => loadCatalog("ko"));

const card = (setup: boolean) => ({
  e: { id: "emp-1", name: "Sample Person", employee_number: "E-1", hire_date: "2024-01-01", updated_at: "2026-12-01T00:00:00Z" },
  d: { classification: {}, employment: null },
  register: { data: undefined },
  facts: { data: undefined },
  personal: { data: undefined },
  title: () => undefined,
  place: { entity: "Example Corp", workplace: null, path: [] },
  setup,
}) as unknown as Card;
const noop = () => undefined;
const correct = (setup: boolean) => renderToStaticMarkup(<FixCorrect c={card(setup)} field="hire_date" onClose={noop} onDone={noop} />);

test("in setup a correction asks no reason", () => {
  expect(correct(true)).not.toContain(t("empFix.why"));
  expect(renderToStaticMarkup(<FixMulti c={card(true)} onClose={noop} onDone={noop} onAct={noop} onExitCase={noop} />)).not.toContain(t("empFix.multi.why"));
});

test("after go-live a correction still asks why", () => {
  expect(correct(false)).toContain(t("empFix.why"));
  expect(renderToStaticMarkup(<FixMulti c={card(false)} onClose={noop} onDone={noop} onAct={noop} onExitCase={noop} />)).toContain(t("empFix.multi.why"));
});

test("in setup a field only a correction can fix opens the correction with no change-or-correct choice", () => {
  const html = renderToStaticMarkup(<FixRevise c={card(true)} field="name" onClose={noop} onCorrected={noop} onChanged={noop} />);
  expect(html).not.toContain(t("empFix.revise.what"));
  expect(html).toContain(t("empFix.cons.pick.setup"));
});

test("after go-live a field no dated change serves also opens straight on the correction", () => {
  const html = renderToStaticMarkup(<FixRevise c={card(false)} field="name" onClose={noop} onCorrected={noop} onChanged={noop} />);
  expect(html).not.toContain(t("empFix.revise.what"));
  expect(html).toContain(t("empFix.cons.pick"));
});

test("after go-live a field a dated change serves keeps the change-or-correct choice", () => {
  const html = renderToStaticMarkup(<FixRevise c={card(false)} field="grade" onClose={noop} onCorrected={noop} onChanged={noop} />);
  expect(html).toContain(t("empFix.revise.what"));
});

test("a first value is recorded at once: no change-or-correct choice, no reason and no review", () => {
  for (const setup of [true, false]) {
    const html = renderToStaticMarkup(<FixRevise c={card(setup)} field="employment_type" onClose={noop} onCorrected={noop} onChanged={noop} />);
    for (const asked of ["empFix.revise.what", "empFix.why", "empFix.review", "empFix.now"] as const) expect(html, `${setup} ${asked}`).not.toContain(t(asked));
    expect(html).toContain(t("empFix.cons.now.first"));
  }
});

test("recording a first hire date never calls itself a correction", () => {
  const c = card(true);
  const html = renderToStaticMarkup(<FixRevise c={{ ...c, e: { ...c.e, hire_date: null } }} field="hire_date" onClose={noop} onCorrected={noop} onChanged={noop} />);
  expect(html).toContain(t("empFix.follows.first"));
  expect(html).not.toContain(t("empFix.follows"));
  expect(html).not.toContain(t("composer.verb.correct"));
});

test("in setup a high-risk correction applies at once, with no second person", () => {
  expect(correct(true)).not.toContain(t("empFix.review"));
  expect(correct(false)).toContain(t("empFix.review"));
});

// After go-live a second person confirms only where a correction confirmer is set; otherwise a passkey applies it at
// once with a review mark. The sheet cannot know which before it is sent, so it promises neither alone.
test("after go-live a high-risk correction is marked for review, not promised to a second person", () => {
  const live = correct(false);
  expect(live).toContain(t("empFix.review"));
  expect(live).toContain(t("empFix.cons.two"));
});

test("in setup the hire-date copy promises neither a second person nor a reason; after go-live it is unchanged", () => {
  const setup = correct(true);
  expect(setup).not.toContain(t("empFix.cons.two"));
  expect(setup).toContain(t("empFix.cons.pick.setup"));
  expect(setup).toContain(t("empFix.cons.now.setup"));
  expect(setup).toContain(t("empFix.follows.hire"));
  const live = correct(false);
  expect(live).toContain(t("empFix.cons.two"));
  expect(live).toContain(t("empFix.cons.pick"));
  expect(live).toContain(t("empFix.follows.hire"));
});
