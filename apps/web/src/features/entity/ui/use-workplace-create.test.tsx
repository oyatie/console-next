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
const hook = (setup: boolean) => {
  let c: WorkplaceCreate | undefined;
  const Probe = () => { c = useWorkplaceCreate(entity, { kinds: true, setup, onSaved: () => {} }); return null; };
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

// After go-live the opening date is asked for, with today shown in the field rather than sent unseen; in setup it may stay blank.
test("after go-live the opening date starts as today in the field, and blank in setup", () => {
  expect(hook(false).w.openedOn).toBe(todayKst());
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
