// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Listing } from "./listing-input";

export const kinds = ["ELECTRIC", "DIESEL", "LPG", "REACH"] as const;
export const conditions = ["USED", "NEW"] as const;
export const types = ["SALE", "RENTAL", "BOTH"] as const;
export const states = ["NEW", "CONTACTED", "CLOSED"] as const;
export type Code =
  | (typeof kinds)[number]
  | (typeof conditions)[number]
  | (typeof types)[number]
  | (typeof states)[number]
  | "DRAFT"
  | "PUBLISHED"
  | "RESERVED"
  | "SOLD"
  | "WITHDRAWN"
  | "USED_SALES"
  | "MAINTENANCE"
  | "OTHER";

// The legacy catalog exposes both PUBLISHED and RESERVED. Internal operators
// may maintain a visible listing but cannot introduce a new public listing.
export function internalStatuses(current?: Listing["status"]): readonly Listing["status"][] {
  if (current === "PUBLISHED") return ["DRAFT", "PUBLISHED", "RESERVED", "SOLD"];
  if (current === "RESERVED") return ["DRAFT", "RESERVED", "SOLD"];
  if (current === "WITHDRAWN") return ["DRAFT", "SOLD", "WITHDRAWN"];
  return ["DRAFT", "SOLD"];
}
