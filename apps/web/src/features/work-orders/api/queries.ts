// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api";
import type { paths } from "@console/api/schema";
import { get } from "../../../lib/query";
export type S = components["schemas"];
export type Order = S["WorkOrderDetail"];
export type Plan = S["DailyPlanSummary"];
export const ordersPath = "/api/v1/work-orders";
export const plansPath = "/api/daily-work-plans";
export const orderQuery = (workOrderId: string) =>
  get("/api/v1/work-orders/{workOrderId}", { params: { path: { workOrderId } } });
export const pageSize = 25;
export const ordersQuery = (offset: number, mine: boolean, status?: S["WorkOrderStatus"]) =>
  get(ordersPath, {
    params: {
      query: { offset, limit: pageSize, assigned_to: mine ? "me" : undefined, status: status ? [status] : undefined },
    },
  });
export const plansQuery = (offset: number, date: string) =>
  get(plansPath, { params: { query: { offset, limit: pageSize + 1, plan_date: date || undefined } } });
export const planQuery = (planId: string) => get("/api/daily-work-plans/{planId}", { params: { path: { planId } } });
export const summaryQuery = (workOrderId: string) =>
  get("/api/work-orders/{workOrderId}", { params: { path: { workOrderId } } });
export const relatedQuery = (workOrderId: string, offset: number) =>
  get("/api/v1/work-orders/{workOrderId}/related", { params: { path: { workOrderId }, query: { offset } } });
export const settlementQuery = (workOrderId: string) =>
  get("/api/v1/work-orders/{workOrderId}/settlement", { params: { path: { workOrderId } } });
export const flowQuery = (id: string, before?: string) =>
  get("/api/v1/workflow-runs/for-object", {
    params: { query: { object_type: "work_order", object_id: id, limit: 25, before } },
  });
export type OptionKind = NonNullable<paths["/api/v1/work-order-options"]["get"]["parameters"]["query"]>["kind"];
export type OptionRow =
  paths["/api/v1/work-order-options"]["get"]["responses"][200]["content"]["application/json"][number];
export const optionsQuery = (kind: OptionKind, branch: string, q: string, offset: number) =>
  get("/api/v1/work-order-options", {
    params: { query: { kind, branch_id: branch || undefined, q: q || undefined, offset } },
  });
