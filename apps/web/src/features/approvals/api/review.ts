// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";

/** Records that a second person reviewed a payroll run approved by its only approver. */
export const acknowledgeSoleHolderReview = (documentId: string) =>
  unwrap(api.POST("/api/v1/approvals/{id}/sole-holder-review", { params: { path: { id: documentId } } }));
