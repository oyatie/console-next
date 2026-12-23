// SPDX-License-Identifier: LicenseRef-Proprietary
/**
 * The roster list of everybody one counted row stands for; null for a list this client does not know. Leavers keep
 * their register, so the missing details of every status are listed. The unplaced list is the roster's, which every
 * reader the row is shown to may open; the placement screen needs more.
 */
export const peopleReviewSearch = (id: string | undefined): { review: string; status?: string } | null =>
  id === "unplaced" ? { review: "unplaced" } : id === "register" ? { review: "register", status: "all" } : null;
