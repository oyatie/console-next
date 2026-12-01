// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";
type S = components["schemas"];
export type Ticket = S["SupportTicketSummary"];
export const routing = (ticket: Ticket) =>
  ticket.routing ?? {
    branch_id: ticket.branch_id ?? null,
    requester_user_id: ticket.requester_user_id ?? null,
    assignee_user_id: ticket.assignee_user_id ?? null,
  };
export type TicketDetail = S["SupportTicketDetail"];
export type Intake = S["TenantSupportIntakeRequest"];
export const blank: Intake = {
  title: "",
  body: "",
  priority: "MEDIUM",
  category: "OPERATIONAL",
  requester_name: "",
  requester_contact: "",
};
export type Choice = S["SupportDeskOptions"]["items"][number];
export type ChoiceKind = "branch" | "assignee" | "site" | "work_order";
export const tickets = "/api/v1/support/tickets";
export const opts = (kind: ChoiceKind, branch_id?: string, site_id?: string, q = "", offset = 0) =>
  get("/api/v1/support/options", { params: { query: { kind, branch_id, site_id, q, offset } } });
export const ticketQuery = (id: string) => get("/api/v1/support/tickets/{id}", { params: { path: { id } } });
export const queue = (cursor: string | undefined, include_untriaged: boolean, status?: Ticket["status"]) =>
  get(tickets, { params: { query: { cursor, include_untriaged, status, limit: 25 } } });
export const categories = [
  "SYSTEM_BUG",
  "ACCESS_REQUEST",
  "OPERATIONAL",
  "EQUIPMENT_INQUIRY",
  "COMPLAINT",
  "OTHER",
] as const;
export const priorities = ["LOW", "MEDIUM", "HIGH", "URGENT"] as const;
export const transitions: Record<Ticket["status"], Ticket["status"][]> = {
  OPEN: ["IN_PROGRESS"],
  IN_PROGRESS: ["ON_HOLD", "RESOLVED"],
  ON_HOLD: ["IN_PROGRESS"],
  RESOLVED: ["CLOSED", "IN_PROGRESS"],
  CLOSED: [],
};
export type DeskCommand =
  | { kind: "create"; body: S["CreateInternalTicketRequest"] }
  | { kind: "intake"; body: Intake }
  | { kind: "assign"; id: string; body: S["AssignTicketRequest"] }
  | { kind: "transition"; id: string; body: S["TransitionTicketRequest"] }
  | { kind: "comment"; id: string; body: S["AddCommentRequest"] }
  | { kind: "link"; id: string; body: S["LinkSupportTicketRequest"] }
  | { kind: "acceptance"; id: string; body: S["RecordSupportTicketAcceptanceRequest"] };

export async function send(command: DeskCommand, key: string): Promise<string | null> {
  const headers = { "Idempotency-Key": key };
  try {
    if (command.kind === "intake") {
      await unwrap(api.POST("/api/v1/support/customer-intake", { headers, body: command.body }));
      return null;
    }
    if (command.kind === "create") return (await unwrap(api.POST(tickets, { headers, body: command.body }))).id;
    const params = { path: { id: command.id } };
    switch (command.kind) {
      case "assign":
        await unwrap(api.POST("/api/v1/support/tickets/{id}/assign", { headers, params, body: command.body }));
        break;
      case "comment":
        await unwrap(api.POST("/api/v1/support/tickets/{id}/comments", { headers, params, body: command.body }));
        break;
      case "transition":
        await unwrap(api.POST("/api/v1/support/tickets/{id}/transition", { headers, params, body: command.body }));
        break;
      case "acceptance":
        await unwrap(
          api.POST("/api/v1/support/tickets/{id}/acceptance", {
            params: { ...params, header: headers },
            body: command.body,
          }),
        );
        break;
      case "link":
        await unwrap(api.POST("/api/v1/support/tickets/{id}/link", { headers, params, body: command.body }));
        break;
    }
    return command.id;
  } catch (error) {
    if (error instanceof ApiError && error.status === 409 && error.code === "command_applied")
      return "id" in command ? command.id : null;
    throw error;
  }
}
