// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { useWorkplaceCreate, type WorkplaceCreate } from "./use-workplace-create";
import { todayKst } from "../../../lib/pure/today";

const seen = vi.hoisted(() => ({ run: undefined as undefined | ((another: boolean, key: string) => Promise<unknown>), create: vi.fn(), seed: {} as Record<string, unknown> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (o: { run: typeof seen.run }) => { seen.run = o.run; return { isPending: false }; } }));
vi.mock("./use-entity-draft", () => ({ useEntityDraft: () => ({ draft: {}, today: "2026-12-15" }) }));
vi.mock("../api", async (real) => ({ ...await real<typeof import("../api")>(), createWorkplace: (...a: unknown[]) => { seen.create(...a); return Promise.resolve({ record: { id: "wp" } }); } }));
vi.mock("../domain/workplace", async (real) => {
  const m = await real<typeof import("../domain/workplace")>();
  return { ...m, emptyWorkplace: () => ({ ...m.emptyWorkplace(), name: " Plant ", ...seen.seed }) };
});

const entity = { id: "entity", biz_kind: "CORPORATION", registrations: [], workplaces: [] } as unknown as LegalEntity;
const hook = (setup: boolean, e = entity) => {
  let c: WorkplaceCreate | undefined;
  const Probe = () => { c = useWorkplaceCreate(e, { kinds: true, setup, onSaved: () => {} }); return null; };
  renderToStaticMarkup(<Probe />);
  return c!;
};

// The owner's setup rule: a 사업장 is made from its name; kind, address, withholding and insurance are filled in before go-live.
// A blank opening date is sent as none: the server then knows nobody entered it.
test("in setup a workplace with only its name is ready and is saved as its name alone", async () => {
  expect(hook(true).ready).toBe(true);
  await seen.run!(false, "key");
  expect(seen.create).toHaveBeenCalledWith(expect.any(String), "entity", { name: "Plant" });
});

test("after go-live a name alone is not enough", () => {
  expect(hook(false).ready).toBe(false);
});

// After go-live the opening date is asked for: today is offered for a further workplace only, for the first one stood there
// before the console did; in setup it may stay blank.
test("after go-live only a further workplace's opening date starts as today, and it stays blank in setup", () => {
  expect(hook(false, { ...entity, workplaces: [{ id: "hq", insurance: [] }] } as unknown as LegalEntity).w.openedOn).toBe(todayKst());
  expect(hook(false).w.openedOn).toBe("");
  expect(hook(false).problems.openedOn).toBe("required");
  expect(hook(true).w.openedOn).toBe("");
});

// A value typed wrong is refused in place, in setup too: it is never dropped by saving the name alone.
test("in setup an address that names no district holds the save; it is never saved as the name alone", () => {
  seen.seed = { regMode: "LATER", address: { road: "Busan Noksan-ro 100", zip: "46752", detail: "", verified: false } };
  try {
    const c = hook(true);
    expect(c.problems.address).toBe("district");
    expect(c.ready).toBe(false);
  } finally { seen.seed = {}; }
});

// The owner's rule: input is never dropped silently. In setup what was answered is saved with the name, and what was not is
// left out of the request, so the server records it as not entered.
test("in setup a workplace answered in part is saved with every answer given, and only the unanswered left out", async () => {
  seen.seed = { regMode: "LATER", address: { road: "Busan Gangseo-gu Noksan-ro 100", zip: "46752", detail: "", verified: false }, independentAccounts: true };
  try {
    const c = hook(true);
    expect(c.ready).toBe(true);
    expect(c.notEntered).toMatchObject({ kind: true, insurance: true, openedOn: true, withholding: false, address: false });
    seen.create.mockClear();
    await seen.run!(false, "key");
    const body = seen.create.mock.calls[0]![2] as Record<string, unknown>;
    expect(body).toMatchObject({ name: "Plant", withholding_mode: "OWN_INDEPENDENT_ACCOUNTS", address: { si_nm: "Busan", sgg_nm: "Gangseo-gu" }, kind_code: null });
    expect(body).not.toHaveProperty("insurance");
    expect(body.opened_on).toBeUndefined();
  } finally { seen.seed = {}; }
});

test("in setup an unanswered withholding is sent as none, never as filed at the head office", async () => {
  seen.seed = { regMode: "LATER", address: { road: "Busan Gangseo-gu Noksan-ro 100", zip: "46752", detail: "", verified: false } };
  try {
    const c = hook(true);
    expect(c.notEntered.withholding).toBe(true);
    seen.create.mockClear();
    await seen.run!(false, "key");
    expect(seen.create.mock.calls[0]![2]).toMatchObject({ withholding_mode: null });
  } finally { seen.seed = {}; }
});

// The address and opening date typed with the legal entity were asked again, from blank, for its first workplace.
test("regression: the first workplace starts from the legal entity's place and opening date, the next one from blank", async () => {
  const place = { source: "JUSO", road_addr_part1: "1 Hanbit-ro", si_nm: "Busan", sgg_nm: "Gangseo-gu", zip_no: "46752", adm_cd: "2644010400", bd_mgt_sn: "2644010400112270007000001" };
  const company = { ...entity, current: { head_office_address: place }, registrations: [{ id: "r", current: { opened_on: "2020-03-02" } }] } as unknown as LegalEntity;
  const c = hook(true, company);
  expect(c.w).toMatchObject({ openedOn: "2020-03-02", address: { road: "1 Hanbit-ro", verified: true } });
  seen.create.mockClear();
  await seen.run!(false, "key");
  expect(seen.create.mock.calls[0]![2], "found by the search once, it keeps its codes").toMatchObject({ opened_on: "2020-03-02", address: place });

  const next = hook(true, { ...company, workplaces: [{ id: "w", insurance: [] }] } as unknown as LegalEntity);
  expect(next.w).toMatchObject({ openedOn: "", address: null });
});
