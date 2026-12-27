// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { createRequirements, entityGaps, registrationGaps } from "./create";
import { emptyDraft, type Draft } from "./draft";

const schema = (name: string) => readFileSync(new URL(`../../../../../../backend/crates/entity/rest/openapi/schemas/${name}.yaml`, import.meta.url), "utf8");
const listed = (name: string) => [...schema(name).match(/^required:\n((?:- [^\n]+\n)+)/m)![1]!.matchAll(/^- (.+)$/gm)].map((m) => m[1]!);
// A draft's revise may leave out the kind and representation mode; create still requires them, as the schema says.
const required = (name: string) => [...listed(name), ...(name === "LegalEntityInput" ? schema(name).match(/complete record also require (\w+) and (\w+)/)!.slice(1) : [])];
const fields = { biz_kind: "kind", name: "name", representatives: "representatives", representation_mode: "representationMode", crn: "crn", head_office_address: "headOffice", opened_on: "openedOn", business_address: "businessAddress", business_types: "businessTypes", unit_taxation: "unitTaxation", tax_office_label: "taxOfficePrinted", tax_type: "taxType" };
const mapped = (names: string[]) => names.map((name) => fields[name as keyof typeof fields]).sort();
const draft = (over: Partial<Draft> = {}): Draft => ({ ...emptyDraft(), bizKind: "CORPORATION", representatives: ["첫 대표", "다른 대표"], ...over });

test("create field markers follow the server's required set and corporation rule", () => {
  const corporation = schema("LegalEntityInput").match(/CORPORATION also requires (\w+) and (\w+)/)!;
  expect(createRequirements(draft()).toSorted()).toEqual(mapped([...required("LegalEntityInput"), corporation[1]!, corporation[2]!]));
  expect(createRequirements(draft({ bizKind: "INDIVIDUAL" })).toSorted()).toEqual(mapped(required("LegalEntityInput")));
  expect(createRequirements(draft({ founding: true })).toSorted()).toEqual(mapped([...required("LegalEntityInput"), corporation[2]!]));
  expect(createRequirements(draft({ representatives: ["한 대표"] }))).toContain("representationMode");
});

test("in setup a company is recorded with its name alone, whatever else is missing", () => {
  const d = { ...emptyDraft(), name: "Hanbit Bio", bizKind: "CORPORATION" as const, representatives: ["First", "Second"] };
  expect(createRequirements(d, true)).toEqual(["name"]);
  expect(entityGaps(d, true)).toEqual([]);
  expect(entityGaps({ ...d, name: " " }, true)).toEqual(["name"]);
});

test("a complete certificate has what its schema says one has", () => {
  const facts = schema("RegistrationInput").match(/A complete one has ([\s\S]*?)\. A create/)![1]!.match(/[a-z]+(?:_[a-z]+)*/g)!.filter((word) => word in fields || word === "brn");
  expect(registrationGaps(emptyDraft()).toSorted()).toEqual([...mapped(facts.filter((word) => word !== "brn")), "brn"].sort());
});

test("entity gaps use the same field requirements and accept the single-representative default", () => {
  const d = draft({ representatives: ["한 대표"] });
  expect(entityGaps(d)).toEqual(createRequirements(d).filter((field) => !["kind", "representatives", "representationMode"].includes(field)));
  expect(entityGaps(draft({ founding: true, representatives: ["한 대표"], name: "법인", headOfficeAddress: { road: "본점 주소", zip: "", detail: "", verified: false } }))).toEqual([]);
});

test("each certificate fact left out is missing, and an optional one never is", () => {
  const complete = draft({ name: "법인", brn: "0000000029", openedOn: "2026-10-01", businessAddress: { road: "사업장 주소", zip: "", detail: "", verified: false }, businessTypes: [{ sector: "제조업", item: "제품", ntsCode: null, ksic: null }], unitTaxation: false, taxType: "01", taxOfficePrinted: "세무서장" });
  expect(registrationGaps(complete)).toEqual([]);
  const empty = emptyDraft();
  for (const field of registrationGaps(empty)) expect(registrationGaps({ ...complete, [field]: empty[field] }), field).toEqual([field]);
  expect(registrationGaps({ ...complete, representatives: [""], crn: "", certIssuedOn: "", issueReason: null })).toEqual([]);
});
