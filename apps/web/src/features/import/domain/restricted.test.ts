// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import rules from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import form from "../../../../../../packages/i18n/src/catalogs/employee-import-form.json" with { type: "json" };
import catalogue from "../../../../../../backend/crates/hr/domain/data/employee.json" with { type: "json" };
import {
  allowedRestrictedTarget,
  allowedTargetsForHeader,
  isAllowedTargetForHeader,
  isDroppedEmployeeImportHeader,
  isPii2RestrictedHeader,
  restrictedKind,
} from "./restricted";
import { draftProblem } from "./mapping";

const AVAILABLE = ["name", "employee_number", "birth_date", "org_unit", "position", "job", "worksite_address", "phone", "rrn", "id_type"] as const;

test("mirrors backend PII-2 and classification.rs restricted headers", () => {
  for (const hit of ["SSN", "employee_ssn", "RRN", "Phone", "MobilePhone", "mobile", "BaseSalary", "hourly_wage", "BankAccount", "account_no", "bank", "s_s_n", "b-a-n-k"]) {
    expect(isPii2RestrictedHeader(hit), hit).toBe(true);
  }
  for (const miss of ["employee_number", "employee_name", "worksite_address", "workplace_name", "leave_balance", "branch_name", "check_in"]) {
    expect(isPii2RestrictedHeader(miss), miss).toBe(false);
  }

  expect(isDroppedEmployeeImportHeader("birth_date")).toBe(false);
  expect(isDroppedEmployeeImportHeader("worksite_address")).toBe(false);
  expect(isDroppedEmployeeImportHeader("name")).toBe(false);

  for (const fragment of rules.restrictedFragmentsKo) {
    if (allowedRestrictedTarget(fragment) === "phone") {
      expect(isDroppedEmployeeImportHeader(`${fragment}_custom`)).toBe(true);
    } else {
      expect(isDroppedEmployeeImportHeader(fragment), fragment).toBe(true);
    }
  }
});

test("restricts target options for restricted headers while allowing governed rrn/phone", () => {
  const koRrn = rules.rrnAliases.find((a) => (a.codePointAt(0) ?? 0) > 127) ?? "rrn";
  const koPhone = rules.phoneAliases.find((a) => (a.codePointAt(0) ?? 0) > 127) ?? "phone";

  expect(allowedRestrictedTarget("account_no")).toBeNull();
  expect(allowedRestrictedTarget("salary")).toBeNull();
  expect(allowedRestrictedTarget("rrn")).toBe("rrn");
  expect(allowedRestrictedTarget(koRrn)).toBe("rrn");
  expect(allowedRestrictedTarget("mobile")).toBe("phone");
  expect(allowedRestrictedTarget(koPhone)).toBe("phone");

  expect(restrictedKind("salary")).toBe("unmapped");
  expect(restrictedKind("rrn")).toBe("rrn");
  expect(restrictedKind("mobile")).toBe("phone");
  expect(restrictedKind("position")).toBeNull();

  expect(allowedTargetsForHeader("salary", AVAILABLE)).toEqual([]);
  expect(allowedTargetsForHeader("account_no", AVAILABLE)).toEqual([]);
  // A bare address word is a home address: no field takes it, and it never passes as a work site.
  expect(allowedTargetsForHeader(rules.pii2AddrFragmentKo, AVAILABLE)).toEqual([]);
  expect(isAllowedTargetForHeader(`[${rules.pii2AddrFragmentKo}]`, "worksite_name")).toBe(false);
  expect(allowedTargetsForHeader("rrn", AVAILABLE)).toEqual(["rrn"]);
  expect(allowedTargetsForHeader("mobile", AVAILABLE)).toEqual(["phone"]);
  expect(allowedTargetsForHeader("employee_name", AVAILABLE)).toEqual([...AVAILABLE]);
  expect(allowedTargetsForHeader("birth_date", AVAILABLE)).toEqual([...AVAILABLE]);
  expect(isDroppedEmployeeImportHeader("id_type")).toBe(false);
  expect(isDroppedEmployeeImportHeader("identity_type")).toBe(false);
  expect(allowedTargetsForHeader("id_type", AVAILABLE)).toEqual([...AVAILABLE]);

  expect(isAllowedTargetForHeader("salary", null)).toBe(true);
  expect(isAllowedTargetForHeader("salary", "job")).toBe(false);
  expect(isAllowedTargetForHeader("rrn", "position")).toBe(false);
  expect(isAllowedTargetForHeader("rrn", "rrn")).toBe(true);
});

test("draftProblem flags disallowed restricted column bindings", () => {
  expect(
    draftProblem({
      header_row: 1,
      skip: false,
      columns: [
        { column: "A", label: "name", target: "name" },
        { column: "B", label: "salary", target: "job" },
      ],
    }),
  ).toBe("restricted");
  expect(
    draftProblem({
      header_row: 1,
      skip: false,
      columns: [
        { column: "A", label: "name", target: "name" },
        { column: "B", label: "salary", target: null },
        { column: "C", label: "rrn", target: "rrn" },
      ],
    }),
  ).toBeNull();
});

test("our own form's restricted columns keep their target in both languages, with or without the required mark", () => {
  const restricted = form.columns.filter((c) => ["rrn", "phone", "address", "personal_email", "register_note"].includes(c.key));
  expect(Object.fromEntries(restricted.map((c) => [c.key, [c.label.ko, c.label.en]]))).toEqual(rules.formLabels);
  for (const c of restricted) {
    for (const header of [c.label.ko, c.label.en].flatMap((l) => [l, `${l} *`])) {
      expect(allowedRestrictedTarget(header), header).toBe(c.key);
      expect(isAllowedTargetForHeader(header, c.key), header).toBe(true);
      expect(isAllowedTargetForHeader(header, "name"), header).toBe(false);
    }
  }
  // Every column of the form keeps its own field, so a filled form is confirmed with nothing dropped.
  for (const c of form.columns) {
    for (const header of [c.label.ko, c.label.en].flatMap((l) => [l, `${l} *`])) expect(isAllowedTargetForHeader(header, c.key), header).toBe(true);
  }
  // The mark is read only on the form's labels, as the server reads it: another registration-number header stays unmapped.
  expect(restrictedKind(`${rules.rrnAliases[1]} *`)).toBe("unmapped");
});

test("a field's own label is read as that field even when it holds a restricted word", async () => {
  const { koImport } = await import("../../../../../../packages/i18n/src/catalogs/ko/import");
  // Each listed label is a field's own Korean label, so the list cannot grow into a header dictionary.
  for (const [target, label] of Object.entries(rules.fieldLabels)) expect(koImport[`import.target.${target}` as keyof typeof koImport], target).toBe(label);
  const own = rules.fieldLabels.severance_interim_date;
  for (const header of [own, own.replace(/\s+/g, "")]) {
    expect(isDroppedEmployeeImportHeader(header), header).toBe(false);
    expect(isAllowedTargetForHeader(header, "severance_interim_date"), header).toBe(true);
  }
  // The restricted word alone, or under another field's words, stays restricted.
  const word = rules.restrictedFragmentsKo.find((w) => own.includes(w))!;
  for (const header of [word, `${word} ${koImport["import.target.hire_date"]}`]) expect(isDroppedEmployeeImportHeader(header), header).toBe(true);
});

test("the home-address headers map to the home address only, as the server reads them", () => {
  expect(rules.addressAliases.length).toBeGreaterThan(0);
  for (const header of rules.addressAliases) {
    expect(isAllowedTargetForHeader(header, "address"), header).toBe(true);
    expect(isAllowedTargetForHeader(header, "name"), header).toBe(false);
  }
});

test("an emergency contact header maps to the contact only, never to the employee's own phone", () => {
  for (const [target, headers] of Object.entries(rules.emergencyContactAliases)) {
    for (const header of headers) {
      expect(isAllowedTargetForHeader(header, target), header).toBe(true);
      expect(isAllowedTargetForHeader(header, "phone"), header).toBe(false);
    }
  }
});

test("every heading the server's catalogue knows is taken here for the same field, and a restricted one for no other", () => {
  let headings = 0;
  for (const { target, aliases, classification } of catalogue.fields) {
    for (const heading of [target, ...aliases]) {
      headings += 1;
      expect(isAllowedTargetForHeader(heading, target), `${heading} as ${target}`).toBe(true);
      if (classification === "restricted") expect(restrictedKind(heading), heading).toBe(target);
      else expect([null, target], heading).toContain(restrictedKind(heading));
    }
  }
  expect(headings).toBeGreaterThan(300);
});
