// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import type { components } from "@console/api";
import { screens } from "../states/registry";
import { AT, authz, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
type S = components["schemas"];
export const list = "/api/v1/support/tickets",
  detail = "/api/v1/support/tickets/{id}";
export const branch = { id: id(901), branch_id: id(901), label: "Harbor branch" };
export const operator = { id: id(902), branch_id: branch.id, label: "Min Kim" };
export async function mount(page: Page, caps: string[]) {
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", {
    status: 200,
    json: {
      ...authz,
      capabilities: caps.map((feature) => ({
        feature,
        org_wide: true,
        scoped: true,
        permission: "allow" as const,
        branch_scope: { kind: "all" as const },
      })),
    },
  });
  return screen;
}
export function ticketFixture(): S["SupportTicketSummary"] {
  return {
    id: id(903),
    origin: "INTERNAL",
    category: "OPERATIONAL",
    priority: "MEDIUM",
    status: "OPEN",
    title: "Door alarm",
    requester_name: "Team lead",
    requester_user_id: operator.id,
    branch_id: branch.id,
    assignee_user_id: operator.id,
    assignee_name: null,
    due_at: null,
    created_at: AT,
    updated_at: AT,
    resolved_at: null,
    closed_at: null,
    site_id: null,
    site_name: null,
    customer_id: null,
    customer_name: null,
    work_order_id: null,
    routing: { branch_id: branch.id, requester_user_id: operator.id, assignee_user_id: null },
  };
}
