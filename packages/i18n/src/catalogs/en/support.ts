// SPDX-License-Identifier: LicenseRef-Proprietary
import { enPlatformRequests } from "./platform-requests";
export const enSupport = {
  ...enPlatformRequests,
  "support.refuse.step_up_required": "Verify your identity again with your registered security key.",
  "support.refuse.requester_cannot_approve": "The requester cannot approve. Ask another vendor operator to approve this request.",
  "support.refuse.no_second_operator": "Another vendor operator with a registered security key is required. Request an additional operator.",
  "support.refuse.not_tenant_approved": "Customer approval is required. Start after the customer approves this request.",
  "support.refuse.request_expired": "The approval deadline passed. Request support access again.",
  "support.refuse.session_ended": "This support session ended. Request a new customer approval if more support is needed.",
  "support.refuse.session_expired": "The approved support time ended. Request support access again.",
  "support.refuse.read_only": "Support sessions allow reads only. Ask the customer's contact to make any changes.",
  "support.refuse.out_of_scope": "This resource is outside the approved scope. Request support access with the required scope.",
  "support.refuse.reveal_not_granted": "The customer did not grant access to this personal data. Use the masked information or contact the customer.",
  "support.refuse.no_tenant_approver": "No account can approve support access. The customer must assign the support access approval permission to an active account."
} as const;
