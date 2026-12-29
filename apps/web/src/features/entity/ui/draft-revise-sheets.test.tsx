// SPDX-License-Identifier: LicenseRef-Proprietary
// A record the import drafted is fixed one fact at a time: in setup the entity sheet asks no "change or correct?" and
// sends what is known; a first address (or any fix in setup) is entered as is, with no move-or-correct choice.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import type { LegalEntity, Workplace } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ReviseSheet, type FieldSpec } from "./record-revise-sheet";
import { WorkplaceMoveSheet } from "./workplace-move-sheet";
import { WorkplaceStatusSheet } from "./workplace-status";

const run = vi.hoisted(() => ({ last: undefined as undefined | ((v: undefined, key: string) => Promise<unknown>) }));
const sent = vi.hoisted(() => ({ body: undefined as unknown }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: undefined, isSuccess: false, dataUpdatedAt: 0 }) }));
vi.mock("../../../lib/react/command", () => ({
  useCommand: (opts: { run: (v: undefined, key: string) => Promise<unknown> }) => ((run.last = opts.run), { isPending: false, error: null, submittedAt: 0, mutate: vi.fn(), reset: vi.fn() }),
}));
vi.mock("../../../lib/live/live", () => ({ onRecordChange: () => () => undefined }));
vi.mock("../api", () => ({
  ENTITY_READS: [], entityQuery: () => ({}), isStale: () => false, readEntity: vi.fn(),
  readVersion: (r: { current?: { version: number } }) => r.current?.version ?? 0,
  reviseEntity: async (_key: string, _id: string, body: unknown) => ((sent.body = body), {}),
  reviseRegistration: vi.fn(), reviseWorkplace: vi.fn(),
}));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ children }: { children: ReactNode }) => <section>{children}</section> }));
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: ({ children, consequence }: { children: ReactNode; consequence: ReactNode }) => <section>{children}<footer>{consequence}</footer></section> }));
vi.mock("./record-address-edit", () => ({ AddressEdit: () => null }));
vi.mock("./entity-error", () => ({ EntityError: () => null }));
vi.mock("./record-conflict", () => ({ Conflict: () => null }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => ((run.last = undefined), (sent.body = undefined)));

// As the import drafts it: no kind, no representatives, no number, no head office yet.
const drafted = { id: "ent-1", biz_kind: null, crn: null, scheduled: [], registrations: [], workplaces: [], current: { version: 1, effective_from: "2026-01-02", name: "Synthetic Co.", representatives: [] } } as unknown as LegalEntity;
const nameSpec: FieldSpec<string> = {
  label: "Name", group: "Registry", owner: { kind: "entity" }, current: "Synthetic Co.", initial: "Synthetic Renamed Co.",
  edit: () => null, show: (v) => v, patch: (v) => ({ name: v }), ready: (v) => v !== "",
};

test("in setup a drafted entity's one-fact revise asks no change-or-correct and sends only what is known", async () => {
  const html = renderToStaticMarkup(<ReviseSheet e={drafted} spec={nameSpec} phase="SETUP" onClose={() => undefined} />);
  expect(html).not.toContain(t("entityRecord.revise.what"));
  await run.last!(undefined, "key");
  expect(sent.body).toMatchObject({ name: "Synthetic Renamed Co.", representatives: [], crn: null, reason_code: expect.any(String) });
  expect(sent.body).not.toHaveProperty("biz_kind", expect.anything());
  expect(sent.body).not.toHaveProperty("representation_mode", expect.anything());
});

test("after go-live the same sheet still asks change or correct", () => {
  const html = renderToStaticMarkup(<ReviseSheet e={drafted} spec={nameSpec} phase="OPERATING" onClose={() => undefined} />);
  expect(html).toContain(t("entityRecord.revise.what"));
});

const site = (address: unknown) => ({ id: "wp-1", headcount: 0, registration_id: null, insurance: [], scheduled: [], current: { version: 1, effective_from: "2026-01-02", name: "Plant", status: "CONTINUING", address } }) as unknown as Workplace;
const holder = { id: "ent-1", registrations: [], workplaces: [] } as unknown as LegalEntity;
const move = (w: Workplace, setup: boolean) => renderToStaticMarkup(<WorkplaceMoveSheet e={holder} w={w} setup={setup} onClose={() => undefined} />);

test("a first address, or any address fix in setup, is entered as is: no move-or-correct choice", () => {
  expect(move(site(null), false)).not.toContain(t("entityOps.move.mode"));
  expect(move(site({ road_addr_part1: "Sample-ro 1" }), true)).not.toContain(t("entityOps.move.mode"));
  expect(move(site(null), false)).not.toContain(t("entityOps.move.pickMode"));
});

test("after go-live a workplace with an address still asks move or correct", () => {
  expect(move(site({ road_addr_part1: "Sample-ro 1" }), false)).toContain(t("entityOps.move.mode"));
});

test("a suspension, which takes no day ahead, says which planned change comes first", () => {
  const planned = { ...site(null), scheduled: [{ version: 2, effective_from: "2027-03-01" }] } as unknown as Workplace;
  const suspend = (w: Workplace) => renderToStaticMarkup(<WorkplaceStatusSheet e={holder} w={w} onClose={() => undefined} />);
  const first = t("entityRecord.planned.first", { date: fmtDate("2027-03-01") });
  expect(suspend(planned)).toContain(first);
  expect(suspend(site(null))).not.toContain(first);
  // A first address is recorded for the state that stands, which the planned one follows.
  expect(move(planned, false)).toContain(first);
});
