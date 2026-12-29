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

test("what a department grant does not reach stands only where a department can be chosen", () => {
  const said = t("accessCodes.caveat.workplace_records");
  expect(shown({ attendance: ["edit"] })).toContain(said);
  expect(shown({ attendance: ["edit"] }, false)).not.toContain(said);
  expect(shown({ attendance: ["view", "approve"] })).not.toContain(said);
});
