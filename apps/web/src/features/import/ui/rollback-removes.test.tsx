// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { Removes } from "./rollback-panel";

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
