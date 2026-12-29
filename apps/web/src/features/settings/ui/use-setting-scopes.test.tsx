// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { get } from "../../../lib/query";
import { entitiesRef } from "../../../reference/entity/api/reads";
import { useSettingScopes } from "./use-setting-scopes";

beforeAll(() => loadCatalog("ko"));

test("a workplace is offered once as a place for a setting, and what is not offered keeps its name", () => {
  const client = new QueryClient();
  const unit = (id: string, kind: string, name: string, status = "ACTIVE") => ({ id, kind, name, status });
  const workplace = (id: string, name: string, closed_on: string | null) => ({ id, current: { name }, closed_on });
  client.setQueryData(entitiesRef.queryKey, { items: [{ id: "entity", current: { name: "Hanbit" }, registrations: [],
    workplaces: [workplace("site", "Plant", null), workplace("shut", "Depot", "2026-12-01")] }] } as never);
  client.setQueryData(get("/api/v1/org-units").queryKey, { items: [unit("root", "COMPANY", "Hanbit Group"), unit("own", "SITE", "Plant"),
    unit("assembly", "DEPARTMENT", "Assembly"), unit("line", "TEAM", "Line 1"), unit("gone", "DEPARTMENT", "Paint", "DISSOLVED")] } as never);
  let scopes!: ReturnType<typeof useSettingScopes>;
  const Read = () => { scopes = useSettingScopes(); return null; };
  renderToStaticMarkup(<QueryClientProvider client={client}><Read /></QueryClientProvider>);
  expect(scopes.options.map(({ label }) => label)).toEqual([
    t("settingsHub.workplace.tenantScope"), `Hanbit (${t("enum.orgChangeTarget.ENTITY")})`, "Hanbit › Plant", "Assembly", "Line 1",
  ]);
  expect(["shut", "own", "gone"].map((id) => scopes.nameOf(id))).toEqual(["Hanbit › Depot", "Plant", "Paint"]);
});
