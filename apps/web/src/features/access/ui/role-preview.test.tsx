// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AccessCatalog } from "../api";
import type { Chosen } from "../domain/grid";
import { RolePreview } from "./role-preview";

beforeAll(() => loadCatalog("ko"));

const shown = (grid: Chosen, departments = true) => {
  const domains = (["hr_basic", "attendance"] as const).map((domain) => ({
    domain, grantable: true, levels: ["view" as const, "edit" as const, "approve" as const],
    operations: [{ operation: `${domain}::approve`, level: "approve" as const }, { operation: `${domain}::edit`, level: "edit" as const }],
  }));
  const kinds = [{ kind: "TENANT" as const, enforceable: true, descendants_only: true }, { kind: "DEPARTMENT" as const, enforceable: departments, descendants_only: true }];
  const cat: AccessCatalog = { domains, levels: ["view", "edit", "approve"], scope_kinds: kinds, reason_domain: "role_change" };
  return renderToStaticMarkup(<RolePreview cat={cat} grid={grid} routed={undefined} />);
};

test("attendance without the staff records says that it also needs them", () => {
  const needs = t("accessGrants.needs", { domain: t("accessCodes.domain.hr_basic"), level: t("accessCodes.level.view") });
  for (const level of ["view", "edit", "approve"] as const) {
    expect(shown({ attendance: [level] })).toContain(needs);
    expect(shown({ attendance: [level], hr_basic: ["view"] })).not.toContain(needs);
  }
  expect(shown({ hr_basic: ["view"] })).not.toContain(needs);
});

test("what a department grant does not reach stands only where a department can be chosen", () => {
  for (const [level, limit] of [["edit", "workplace_records"], ["approve", "workplace_overtime"]] as const) {
    const said = t(`accessCodes.caveat.${limit}`);
    expect(shown({ attendance: [level] })).toContain(said);
    expect(shown({ attendance: [level] }, false)).not.toContain(said);
    expect(shown({ attendance: ["view"] })).not.toContain(said);
  }
});
