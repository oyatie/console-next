// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { formatValueInForce, parseSettingInput, parseSettingsSection } from "./catalog";
import type { SummaryCopy } from "./summaries";

function codeEntry(allowed?: string[]): components["schemas"]["SettingEntry"] {
  return {
    key: "approval.policy.org_structure",
    kind: { type: "code", allowed },
    default: "none",
    value: "none",
    looser_when: "higher",
    governance: "tenant",
    legal_basis: null,
    version: "code_default",
    effective_from: null,
    source: { layer: "tenant", scope_entity_id: null },
    chain: [],
    scheduled: [],
  };
}

test("parseSettingInput rejects empty and disallowed values for code entries", () => {
  const restricted = codeEntry(["none", "POLICY_UPDATE"]);
  expect(parseSettingInput(restricted, "")).toEqual({ ok: false, problem: "invalidValue" });
  expect(parseSettingInput(restricted, "   ")).toEqual({ ok: false, problem: "invalidValue" });
  expect(parseSettingInput(restricted, "UNKNOWN_CODE")).toEqual({ ok: false, problem: "invalidValue" });
  expect(parseSettingInput(restricted, " POLICY_UPDATE ")).toEqual({ ok: true, value: "POLICY_UPDATE" });

  const openCode = codeEntry();
  expect(parseSettingInput(openCode, "")).toEqual({ ok: false, problem: "invalidValue" });
  expect(parseSettingInput(openCode, "custom")).toEqual({ ok: true, value: "custom" });
});

test("the value in force is what applies, not a choice that still waits for its confirmation", () => {
  const copy: SummaryCopy = (id, values) => [id, ...Object.values(values ?? {})].join(" ");
  const entry = { ...codeEntry(["approval", "recorded"]), key: "attendance.overtime_recognition", value: "approval" };
  const waiting = formatValueInForce({ ...entry, until_confirmed: "recorded" }, copy);
  expect(waiting).toMatch(/^settingsHub\.policy\.beforeConfirmation .*recorded/);
  expect(formatValueInForce(entry, copy)).toMatch(/approval/);
  expect(formatValueInForce({ ...entry, value: "recorded", until_confirmed: "recorded" }, copy)).not.toMatch(/beforeConfirmation/);
});

test("a saved link to the retired rollout section opens the overview", () => {
  expect(parseSettingsSection("rollout")).toBe("overview");
  expect(parseSettingsSection("reasons")).toBe("reasons");
});
