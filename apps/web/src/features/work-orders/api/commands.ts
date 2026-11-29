// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, assertWorkOrderApprovalPasskey, unwrap } from "@console/api";
import {
  choice,
  types,
  causes,
  priorities,
  results,
  instant,
  val,
  type Values,
  type Task,
  type Line,
  type Person,
  type Command,
} from "../domain/forms";
import type { Order, Plan } from "./queries";
export type Input = {
  kind: Command;
  d: Values;
  lines: Line[];
  tasks: Task[];
  secondary: Person[];
  order?: Order;
  plan?: Plan;
};
export type Outcome = { id?: string; key?: string };
export async function execute(input: Input, key: string): Promise<Outcome> {
  try {
    return await send(input, key);
  } catch (e) {
    if (e instanceof ApiError && e.status === 409 && e.code === "command_applied") return { key };
    throw e;
  }
}
async function send({ kind, d, lines, tasks, secondary, order, plan }: Input, key: string): Promise<Outcome> {
  const headers = { "Idempotency-Key": key, ...(order && (kind==="edit"||kind==="setPriority"||kind==="assign")?{"If-Match":`"${order.updated_at}"`}:{}) };
  const at = (k: string) => val(d, k);
  const workOrderId = order?.id ?? "";
  const path = { workOrderId };
  const params = { path };
  const sid = order?.settlement?.id ?? "";
  const settlement = { path: { settlementId: sid } };
  const planParams = { path: { planId: plan?.id ?? "" } };
  switch (kind) {
    case "create": {
      const r = await unwrap(
        api.POST("/api/work-orders", {
          headers,
          body: {
            branch_id: at("branch"),
            management_no: at("asset"),
            symptom: at("symptom"),
            customer_request: at("request") || undefined,
            target_due_at: at("due") ? instant(at("due")) : undefined,
            maintenance_type: choice(d, "classification", types),
            maintenance_cause: choice(d, "cause", causes),
          },
        }),
      );
      return { id: r.id };
    }
    case "edit": {
      const body: Partial<{
        symptom: string;
        customer_request: string;
        maintenance_type: (typeof types)[number];
        maintenance_cause: (typeof causes)[number];
      }> = {};
      if (at("symptom") !== order?.symptom) body.symptom = at("symptom");
      if (at("request") !== (order?.customer_request ?? "")) body.customer_request = at("request");
      if (at("classification") && at("classification") !== order?.maintenance_type)
        body.maintenance_type = choice(d, "classification", types);
      if (at("cause") && at("cause") !== order?.maintenance_cause) body.maintenance_cause = choice(d, "cause", causes);
      await unwrap(api.PATCH("/api/work-orders/{workOrderId}", { params, headers, body }));
      break;
    }
    case "setPriority":
      await unwrap(
        api.PATCH("/api/work-orders/{workOrderId}/priority", {
          params,
          headers,
          body: { priority: choice(d, "priority", priorities) },
        }),
      );
      break;
    case "assign":
      await unwrap(
        api.PUT("/api/work-orders/{workOrderId}/assignments", {
          params,
          headers,
          body: {
            assignments: [
              { mechanic_id: at("primary"), role: "PRIMARY" },
              ...secondary.map((p) => ({ mechanic_id: p.id, role: "SECONDARY" as const })),
            ],
            admin_approver_id: at("adminApprover") || undefined,
            executive_approver_id: at("executiveApprover") || undefined,
          },
        }),
      );
      break;
    case "start":
      await unwrap(api.POST("/api/work-orders/{workOrderId}/start", { params, headers }));
      break;
    case "report":
      await unwrap(
        api.POST("/api/work-orders/{workOrderId}/report", {
          params,
          headers,
          body: {
            diagnosis: at("diagnosis"),
            action_taken: at("actionTaken"),
            result_type: choice(d, "result", results),
          },
        }),
      );
      break;
    case "approve":
      await unwrap(
        api.POST("/api/work-orders/{workOrderId}/approve", { params, headers, body: { comment: at("comment") } }),
      );
      break;
    case "approvePasskey":
      await unwrap(
        api.POST("/api/v1/mobile/work-orders/{workOrderId}/approve", {
          params,
          headers,
          body: { comment: at("comment"), step_up: await assertWorkOrderApprovalPasskey(workOrderId) },
        }),
      );
      break;
    case "reject":
      await unwrap(
        api.POST("/api/v1/work-orders/{workOrderId}/reject", { params, headers, body: { memo: at("reason") } }),
      );
      break;
    case "target":
      await unwrap(
        api.POST("/api/work-orders/{workOrderId}/target-change-requests", {
          params,
          headers,
          body: { requested_target_due_at: instant(at("due")), reason: at("reason") },
        }),
      );
      break;
    case "reviewTarget":
      await unwrap(
        api.POST("/api/target-change-requests/{requestId}/review", {
          params: { path: { requestId: at("chooseTarget") } },
          headers,
          body: {
            decision: choice(d, "decision", ["APPROVED", "REJECTED"] as const),
            memo: at("comment") || undefined,
          },
        }),
      );
      break;
    case "vendorWork":
      await unwrap(
        api.POST("/api/work-orders/{workOrderId}/outsource-works", {
          params,
          headers,
          body: { vendor_name: at("vendor"), vendor_contact: at("contact") || undefined, reason: at("reason") },
        }),
      );
      break;
    case "dispatch":
      await unwrap(
        api.POST("/api/v1/work-orders/{workOrderId}/p1-dispatch", {
          params,
          headers,
          body: {
            include_region: at("includeRegion") === "true",
            incident_location:
              at("latitude") && at("longitude")
                ? { latitude: Number(at("latitude")), longitude: Number(at("longitude")) }
                : undefined,
          },
        }),
      );
      break;
    case "newSettlement":
      await unwrap(
        api.POST("/api/v1/work-orders/{workOrderId}/settlement", {
          params: { path, header: headers },
          headers,
          body: {
            lines: lines.map((l, i) => ({
              kind: l.kind,
              label: l.label.trim(),
              amount_krw: Number(l.amount),
              sort_order: i + 1,
              source_ref: l.reference.trim() || undefined,
            })),
            note: at("note") || undefined,
          },
        }),
      );
      break;
    case "submitSettlement":
      await unwrap(api.POST("/api/v1/settlements/{settlementId}/submit", { params: settlement, headers }));
      break;
    case "reviewSettlement":
      await unwrap(
        api.POST("/api/v1/settlements/{settlementId}/review", {
          params: settlement,
          headers,
          body: {
            decision: choice(d, "decision", ["APPROVED", "RETURNED"] as const),
            comment: at("comment") || undefined,
          },
        }),
      );
      break;
    case "voidSettlement":
      await unwrap(
        api.POST("/api/v1/settlements/{settlementId}/void", {
          params: settlement,
          headers,
          body: { reason: at("reason") },
        }),
      );
      break;
    case "newPlan": {
      const r = await unwrap(
        api.POST("/api/daily-work-plans", {
          headers,
          body: {
            branch_id: at("branch"),
            mechanic_id: at("mechanic"),
            plan_date: at("planDate"),
            items: tasks.map((t) => ({ work_order_id: t.id, description: t.description.trim() })),
          },
        }),
      );
      return { id: r.id };
    }
    case "sendPlan":
      await unwrap(api.POST("/api/daily-work-plans/{planId}/request-review", { params: planParams, headers }));
      break;
    case "reviewPlan":
      await unwrap(
        api.POST("/api/daily-work-plans/{planId}/review", {
          params: planParams,
          headers,
          body: {
            decision: choice(d, "decision", ["APPROVED", "REJECTED"] as const),
            memo: at("comment") || undefined,
          },
        }),
      );
      break;
    case "confirmPlan":
      await unwrap(api.POST("/api/daily-work-plans/{planId}/confirm", { params: planParams, headers }));
      break;
  }
  return {};
}
