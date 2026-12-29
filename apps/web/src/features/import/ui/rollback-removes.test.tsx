// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { Removes, Stays } from "./rollback-panel";

beforeAll(() => loadCatalog("ko"));

test("a setup rollback lists the legal entities, workplaces and departments it removes, each kind on its own line", () => {
  const out = renderToStaticMarkup(<Removes removes={{
    legal_entities: [{ id: "entity-1", name: "Synthetic One Co." }],
    workplaces: [{ id: "site-1", name: "Head office" }, { id: "site-2", name: "Plant" }],
    departments: [],
  }} />);
  expect(out).toContain(`aria-label="${t("importRollback.removes")}"`);
  expect(out).toContain(t("importRollback.removes.legalEntities", { names: "Synthetic One Co." }));
  expect(out).toContain(t("importRollback.removes.workplaces", { names: "Head office, Plant" }));
  expect(out).not.toContain(t("importRollback.removes.departments", { names: "" }));
  expect(renderToStaticMarkup(<Removes removes={{ legal_entities: [], workplaces: [], departments: [] }} />)).toBe("");
});

test("a setup rollback says what stays and who is placed there, the first three by name", () => {
  const out = renderToStaticMarkup(<Stays stays={[
    { kind: "workplace", records: [{ id: "site-1", name: "Head office" }], people: 1, held_by: ["Synthetic One"] },
    { kind: "department", records: [{ id: "unit-1", name: "Sales" }, { id: "unit-2", name: "Lab" }], people: 5, held_by: ["Synthetic One", "Synthetic Three", "Synthetic Two"] },
  ]} />);
  expect(out).toContain(`aria-label="${t("importRollback.staysLabel")}"`);
  expect(out).toContain(`${t("importRollback.stays.workplace", { names: "Head office" })} · ${t("importRollback.stays.people", { people: 1, names: "Synthetic One" })}`);
  expect(out).toContain(`${t("importRollback.stays.department", { names: "Sales, Lab" })} · ${t("importRollback.stays.people", { people: 5, names: "Synthetic One, Synthetic Three, Synthetic Two, …" })}`);
  expect(out).not.toContain(t("importRollback.stays.changed"));
  expect(renderToStaticMarkup(<Stays stays={[{ kind: "department", records: [{ id: "unit-1", name: "Sales" }], people: 0, held_by: [] }]} />)).toContain(t("importRollback.stays.changed"));
});
