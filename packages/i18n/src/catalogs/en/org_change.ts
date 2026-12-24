// SPDX-License-Identifier: LicenseRef-Proprietary
export const enOrgChangeRefusals = {
  "org_change.refuse.not_drafter": "Only the drafter can edit or resubmit a change returned for revision. Ask the drafter to do it.",
  "org_change.refuse.withdraw_not_allowed": "Only the drafter, or someone who can edit the organization this change covers, can withdraw a change in approval.",
  "org_change.refuse.reason_required": "Enter a reason. It stays on record.",
  "org_change.refuse.check_changed": "Not submitted: the preflight result changed. Check it and submit again.",
  "org_change.refuse.warning_unacknowledged": "Not submitted: a warning is not confirmed yet. Check it and submit again.",
  "org_change.refuse.missing_grant": "Your permission for this organization change is missing or expired. Ask an access administrator to check the required permission.",
  "org_change.refuse.identity_unbound": "The requester or decider identity could not be verified. Ask someone with account management permission to link the account to its personnel record or complete its identity review.",
} as const;
