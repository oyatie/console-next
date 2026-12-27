// SPDX-License-Identifier: LicenseRef-Proprietary
// An issued recovery gives a fresh code to the two who opened it, until somebody has a passkey again.
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { OpsRecoveryRead, Org } from "../api";
import { OpsRecovery } from "./ops-recovery";

const me = vi.hoisted(() => ({ id: "op-1" }));
vi.mock("../api", async (original) => ({ ...(await original<object>()), operatorId: () => me.id }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ mutate: vi.fn(), isPending: false }) }));
vi.mock("./clock-recovery", () => ({ ClockRecovery: () => null }));
beforeAll(() => loadCatalog("en"));

const org = { id: "org-1", name: "Bakery", status: "ACTIVE" } as Org;
const issued = {
  state: "ISSUED", recovery_available: true, ops_enrolled: true, ops_has_passkey: false, second_operator_available: true,
  active_accounts: 2, hold_hours: 24, code_ttl_minutes: 10,
  request: { id: "r", requested_by: "op-1", approved_by: "op-2", hold_until: "2026-12-27T00:00:00Z" },
} as unknown as OpsRecoveryRead;
const view = (over: Partial<OpsRecoveryRead> = {}) => renderToStaticMarkup(<OpsRecovery org={org} data={{ ...issued, ...over }} onIssued={() => undefined} />);

test("a lost or expired recovery code is replaced in place by either of the two operators", () => {
  for (const id of ["op-1", "op-2"]) {
    me.id = id;
    expect(view()).toContain(t("opsRecovery.issueAgain"));
  }
});

test("no fresh code once a passkey exists, nor for a third operator", () => {
  me.id = "op-1";
  expect(view({ ops_has_passkey: true })).not.toContain(t("opsRecovery.issueAgain"));
  me.id = "op-3";
  expect(view()).not.toContain(t("opsRecovery.issueAgain"));
});
