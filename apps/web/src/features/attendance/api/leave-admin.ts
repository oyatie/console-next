// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import { get } from "../../../lib/query";

export type LeaveRosterEntry = components["schemas"]["LeaveRosterEntry"];
export type LeavePromotionRequest = components["schemas"]["LeavePromotionRequest"];
export type LeaveRefusalRequest = components["schemas"]["LeaveRefusalRequest"];
export type PromotionTrack = LeavePromotionRequest["track"];

export const PROMOTION_TRACKS: readonly PromotionTrack[] = ["annual", "first_year_early", "first_year_late"];

export const leaveBalancesQuery = get("/api/v1/leave/balances");
export const branchesQuery = get("/api/v1/branches");

/** Targeted per-employee directory lookup used only when a balance row omits linked account/branch fields. */
export const directoryPersonSearchQuery = (search: string) =>
  get("/api/v1/directory/people", {
    params: { query: { search, limit: 20, include_inactive: false } },
  });

export const pushLeavePromotion = (body: LeavePromotionRequest) =>
  unwrap(api.POST("/api/v1/leave/promotions", { body }));

export const pushLeaveRefusalNotice = (body: LeaveRefusalRequest) =>
  unwrap(api.POST("/api/v1/leave/refusal-notices", { body }));
