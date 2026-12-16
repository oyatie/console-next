// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { AccessEffective } from "../api";
import { grantScopeNames } from "./access";

const entry = (kind: string, node_name?: string, enforcement = "ENFORCED") => ({ domain: "hr_basic", level: "view", enforcement, scope: { kind, node_name } });
const access = (entries: ReturnType<typeof entry>[], is_ops = false) => ({ is_ops, entries }) as unknown as AccessEffective;

test("the scopes an account works in now: none past the tenant, else each granted place once", () => {
  expect(grantScopeNames(access([entry("LEGAL_ENTITY", "Entity A"), entry("TENANT")]))).toBeNull();
  expect(grantScopeNames(access([entry("LEGAL_ENTITY", "Entity A")], true))).toBeNull();
  expect(grantScopeNames(access([entry("LEGAL_ENTITY", "Entity A"), entry("LEGAL_ENTITY", "Entity A"), entry("WORKPLACE", "Head office"), entry("TENANT", undefined, "PREPARED")]))).toEqual(["Entity A", "Head office"]);
});
