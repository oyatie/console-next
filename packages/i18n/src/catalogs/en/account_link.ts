// SPDX-License-Identifier: LicenseRef-Proprietary
export const enAccountLinkRefusals = {
  "account_link.refuse.not_own_record": "Choose the employee matching your account. If none matches, confirm the employee's full name before linking.",
  "account_link.refuse.withdraw_ineligible": "Only the person who linked their own account can withdraw it before review.",
  "account_link.refuse.review_ineligible": "An independent person with account management permission must review this binding.",
  "account_link.refuse.review_stale": "This binding has changed or this decision has already been recorded. Refresh and check the current binding.",
  "account_link.refuse.solo_ineligible": "You can link your own account only while you are the sole eligible operator and your account is unlinked. Ask another account manager to link it.",
  "account_link.refuse.employee_taken": "This employee is already linked to another account. Choose another employee.",
  "account_link.refuse.employee_left": "This employee has left. A login can be issued or linked only while the employee is employed.",
  "account_link.refuse.former_login": "A former employee still opens their own certificates with this login. Issue the other employee a login of their own.",
  "account_link.refuse.identity_unbound": "The requester or decider identity could not be verified. Ask someone with account management permission to link the account to its personnel record or complete its identity review.",
} as const;
