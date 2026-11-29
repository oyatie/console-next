// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type Schema = components["schemas"];
export type Listing = Schema["SalesListingView"];
export type ListingInput = Schema["CreateListingRequest"];
export type ListingPatch = Schema["UpdateListingRequest"];

export const optionalText = [
  "badge",
  "usage_label",
  "condition_label",
  "availability",
  "location",
  "description",
  "equipment_id",
] as const;
export const numbers = ["capacity_milli", "model_year", "usage_hours", "price_won", "sort_weight"] as const;
export const maximum = {
  model_name: 200,
  badge: 60,
  usage_label: 80,
  condition_label: 80,
  availability: 80,
  location: 120,
  description: 4000,
  equipment_id: 36,
};
export type Draft = Record<(typeof optionalText)[number] | (typeof numbers)[number] | "model_name", string> &
  Pick<ListingInput, "kind" | "condition" | "listing_type" | "status">;

export function draftFrom(row?: Listing): Draft {
  return {
    kind: row?.kind ?? "ELECTRIC",
    condition: row?.condition ?? "USED",
    listing_type: row?.listing_type ?? "SALE",
    status: row?.status ?? "DRAFT",
    model_name: row?.model_name ?? "",
    badge: row?.badge ?? "",
    usage_label: row?.usage_label ?? "",
    condition_label: row?.condition_label ?? "",
    availability: row?.availability ?? "",
    location: row?.location ?? "",
    description: row?.description ?? "",
    equipment_id: row?.equipment_id ?? "",
    capacity_milli: String(row?.capacity_milli ?? ""),
    model_year: String(row?.model_year ?? ""),
    usage_hours: String(row?.usage_hours ?? ""),
    price_won: String(row?.price_won ?? ""),
    sort_weight: String(row?.sort_weight ?? 0),
  };
}

export function listingInput(d: Draft): ListingInput | null {
  if (!d.model_name.trim() || d.model_name.length > maximum.model_name) return null;
  if (d.equipment_id && !/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(d.equipment_id)) return null;
  const body: ListingInput = {
    kind: d.kind,
    condition: d.condition,
    listing_type: d.listing_type,
    status: d.status,
    model_name: d.model_name.trim(),
    sort_weight: 0,
  };
  for (const field of optionalText) {
    if (d[field].length > maximum[field]) return null;
    body[field] = d[field].trim() || null;
  }
  for (const field of numbers) {
    if (!d[field].trim() && field !== "sort_weight") {
      body[field] = null;
      continue;
    }
    if (!/^-?\d+$/.test(d[field])) return null;
    const value = Number(d[field]);
    if (
      !Number.isSafeInteger(value) ||
      (field === "model_year" && (value < 1980 || value > 2100)) ||
      (field === "capacity_milli" && value < 1) ||
      (field === "usage_hours" && (value < 0 || value > 2147483647)) ||
      (field === "price_won" && value < 0) ||
      (field === "sort_weight" && (value < -2147483648 || value > 2147483647))
    )
      return null;
    body[field] = value;
  }
  return body;
}

/** Only send fields the operator changed. An explicit null clears an optional value. */
export function changedFields(before: ListingInput, after: ListingInput): ListingPatch {
  return Object.fromEntries(
    Object.entries(after).filter(([k, value]) => before[k as keyof ListingInput] !== value),
  );
}
