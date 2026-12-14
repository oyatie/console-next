// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { mergeRoleInputs, resolvePolicyLabel, summarizeEffectiveGrants } from "./analyzer";

test("mergeRoleInputs deduplicates picked roles and comma-separated overrides in order", () => {
  expect(mergeRoleInputs(["HR Operator", "Payroll Viewer"], " Payroll Viewer , auditor , , ops_read ")).toEqual([
    "HR Operator",
    "Payroll Viewer",
    "auditor",
    "ops_read",
  ]);
});

test("resolvePolicyLabel attaches catalog or draft title while preserving the policy key", () => {
  const draftUuid = "00000000-0000-4000-8000-000000000710";
  const catalog = [{ id: "id-1", stable_key: "pol.hr_baseline", title: "Default HR baseline" }];
  const drafts = [{ id: draftUuid, draft_key: "hr.self_read", title: "Self profile read" }];
  expect(resolvePolicyLabel("pol.hr_baseline", catalog, drafts)).toBe("Default HR baseline (pol.hr_baseline)");
  expect(resolvePolicyLabel(`draft:${draftUuid}`, catalog, drafts)).toBe(`Self profile read (draft:${draftUuid})`);
  expect(resolvePolicyLabel(draftUuid, catalog, drafts)).toBe(`Self profile read (${draftUuid})`);
  expect(resolvePolicyLabel("pol-1", catalog, drafts)).toBe("pol-1");
});

test("summarizeEffectiveGrants collapses levels and caveats per domain and grant in catalog order", () => {
  const rows = summarizeEffectiveGrants(
    [
      {
        domain: "integrity",
        level: "edit",
        grant_id: "g-2",
        role_id: "r-2",
        role_name_ko: "Integrity Reviewer",
        scope: { kind: "TENANT", include_descendants: true },
        enforcement: "ENFORCED",
        caveats: ["scope_people"],
      },
      {
        domain: "hr_basic",
        level: "edit",
        grant_id: "g-1",
        role_id: "r-1",
        role_name_ko: "HR Operator",
        scope: { kind: "LEGAL_ENTITY", node_id: "e-1", node_name: "HQ", include_descendants: true },
        enforcement: "ENFORCED",
        caveats: ["scope_people", "scope_register"],
      },
      {
        domain: "hr_basic",
        level: "view",
        grant_id: "g-1",
        role_id: "r-1",
        role_name_ko: "HR Operator",
        scope: { kind: "LEGAL_ENTITY", node_id: "e-1", node_name: "HQ", include_descendants: true },
        enforcement: "ENFORCED",
        caveats: ["scope_people"],
      },
    ],
    ["hr_basic", "pay"],
  );
  expect(rows.map((r) => ({ domain: r.domain, levels: r.levels, caveats: r.caveats }))).toEqual([
    { domain: "hr_basic", levels: ["view", "edit"], caveats: ["scope_people", "scope_register"] },
    { domain: "integrity", levels: ["edit"], caveats: ["scope_people"] },
  ]);
});
