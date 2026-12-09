// SPDX-License-Identifier: LicenseRef-Proprietary
import { id } from "../mock/fixtures";

const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return zero approval items, missing document, or zero submittable definitions.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope; supporting reads succeed.",
} as const;

export const approvalsScreens = [
  {
    key: "approvals",
    path: "/approvals",
    read: "/api/v1/approvals",
    states,
    registry: "approvals--worklist",
    live: "e2e/mock/approvals-console.spec.ts",
  },
  {
    key: "approval-viewer",
    path: `/approvals/${id(1)}`,
    read: "/api/v1/approvals/{id}",
    states,
    registry: "approvals-id--viewer",
    live: "e2e/mock/approval-viewer.spec.ts",
  },
  {
    key: "approval-new",
    path: "/approvals/new",
    read: "/api/v1/workflow-studio/submittable-definitions",
    states,
    registry: "approvals-new--form",
    live: "e2e/mock/wave6-console.spec.ts",
  },
] as const;

export type ApprovalsState = keyof typeof states;
