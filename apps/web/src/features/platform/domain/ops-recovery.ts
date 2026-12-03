// SPDX-License-Identifier: LicenseRef-Proprietary
import type { OpsRecoveryRead } from "../api";

/** A tenant with no recovery under way: its sections hold the room while the recovery read is out. */
export const NO_RECOVERY: OpsRecoveryRead = { request: null, state: null, recovery_available: false, ops_has_passkey: false, ops_enrolled: false,
  second_operator_available: true, active_accounts: 0, hold_hours: 24, code_ttl_minutes: 10 };

/** One primary action, or the prerequisite the operator must satisfy. */
export function recoveryAction(state: "WAITING_APPROVAL" | "HOLD" | "READY" | "ISSUED" | "CANCELLED" | null, enrolled: boolean, second: boolean, party: boolean, active = true, holdUntil?: string | null, now = Date.now()) {
  if (state === "HOLD" && holdUntil && Date.parse(holdUntil) <= now) state = "READY";
  if (!active && (state === null || state === "READY")) return "inactive";
  switch (state) {
    case "WAITING_APPROVAL": return party ? "otherOperator" : "approve";
    case "HOLD": return "hold";
    case "READY": return party ? "issue" : "notParty";
    case "ISSUED": return "issued";
    case "CANCELLED": return "cancelled";
    default: return !enrolled ? "notEnrolled" : !second ? "noSecondOperator" : "open";
  }
}
