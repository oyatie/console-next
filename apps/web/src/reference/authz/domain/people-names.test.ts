// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { AccessEffective } from "../api";
import { accessRefusal } from "./access";
import { operationAccess } from "./operation-access";
import { namesBeyondDirectory, peopleNamesAccess } from "./people-names";

type Row = AccessEffective["entries"][number];
const row = (domain: Row["domain"], level: Row["level"], kind: Row["scope"]["kind"], node_id: string | null = null) =>
  ({ domain, level, scope: { kind, node_id, include_descendants: true }, enforcement: "ENFORCED", grant_id: `${domain}-${node_id}` }) as Row;
const access = (...entries: Row[]) => ({ is_ops: false, entries }) as unknown as AccessEffective;

// The route's generated requirement is compared with these two in route-read-contract.test.ts.
const peoplePage = { destinations: [operationAccess["GET /api/v1/employees"], ...peopleNamesAccess.destinations] };

test("the people page opens for the directory and for each line that names the people it is about", () => {
  for (const held of [row("hr_basic", "view", "DEPARTMENT", "d"), row("exit", "view", "WORKPLACE", "w"), row("bank", "view", "TENANT"), row("appointment", "edit", "DEPARTMENT", "d")])
    expect(accessRefusal(access(held), peoplePage), held.domain).toBeNull();
  expect(accessRefusal(access(row("appointment", "view", "TENANT"), row("pay", "view", "TENANT")), peoplePage)).toBe("access_denied");
});

test("the way to the people of those lines is shown only where the directory does not cover them", () => {
  const exits = row("exit", "view", "TENANT");
  expect(namesBeyondDirectory(access(row("hr_basic", "view", "WORKPLACE", "w"), exits))).toBe(true);
  expect(namesBeyondDirectory(access(row("hr_basic", "view", "WORKPLACE", "w"), row("exit", "view", "WORKPLACE", "w")))).toBe(false);
  expect(namesBeyondDirectory(access(row("hr_basic", "view", "TENANT"), exits))).toBe(false);
  expect(namesBeyondDirectory(access(row("hr_basic", "view", "WORKPLACE", "w")))).toBe(false);
  expect(namesBeyondDirectory({ ...access(exits), is_ops: true })).toBe(false);
});
