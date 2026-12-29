// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import type { AttentionInboxItem } from "./inbox-filter";
import { peopleReviewSearch } from "./people-review";

type FacetCount = components["schemas"]["EmployeeFacetCount"];

export function statusCount(list: readonly FacetCount[] | undefined, ...values: string[]): number | undefined {
  if (!list) return undefined;
  const hits = values
    .map(val => list.find(entry => entry.value === val))
    .filter((hit): hit is FacetCount => Boolean(hit));
  if (hits.length === 0) return undefined;
  return hits.find(hit => hit.count > 0)?.count ?? hits[0]!.count;
}

export function splitPayrollNote(row: AttentionInboxItem): { dueText?: string; checkText: string } {
  const reason = row.context?.reason?.trim();
  if (row.kind === "payroll" && reason?.includes(" · ")) {
    const idx = reason.indexOf(" · ");
    return {
      dueText: row.due ? undefined : reason.slice(0, idx),
      checkText: reason.slice(idx + 3),
    };
  }
  return {
    checkText: row.site && row.context?.worksite_name ? row.site : reason || row.title,
  };
}

type PeopleCheckRow = {
  key: string;
  labelKey:
    | "home.worklist.strip.register"
    | "home.worklist.peopleSubMissing"
    | "home.review.unplaced"
    | "roster.review.department"
    | "home.review.identity"
    | "home.part.failedActions"
    | "home.worklist.probationEnding"
    | "home.worklist.contractEnding";
  indent?: boolean;
  count: number;
  to: "/people";
  search?: Record<string, string | boolean>;
};

export function buildPeopleChecks(
  review: components["schemas"]["EmployeeFacets"]["review"],
  items: readonly AttentionInboxItem[],
): PeopleCheckRow[] {
  const rows: PeopleCheckRow[] = [];
  if (review.register_review_required > 0) {
    rows.push({
      key: "register",
      labelKey: "home.worklist.strip.register",
      count: review.register_review_required,
      to: "/people",
      // The count is of every status, leavers included.
      search: { review: "register", status: "all" },
    });
    if (review.address_missing) {
      rows.push({
        key: "register-address",
        indent: true,
        labelKey: "home.worklist.peopleSubMissing",
        count: review.address_missing,
        to: "/people",
        search: { addressMissing: true, status: "all" },
      });
    }
  }
  const unplacedCount = review.department_missing ?? review.home_branch_review_required;
  if (unplacedCount > 0) {
    // Someone may have a workplace and still no department: the row names what was counted, and the list is of them.
    const [labelKey, search] = review.department_missing === undefined
      ? ["home.review.unplaced", peopleReviewSearch("unplaced")!] as const : ["roster.review.department", { review: "department" }] as const;
    rows.push({ key: "unplaced", labelKey, count: unplacedCount, to: "/people", search });
  }
  if (review.identity_review_required > 0) {
    rows.push({
      key: "identity",
      labelKey: "home.review.identity",
      count: review.identity_review_required,
      to: "/people",
      search: { review: "identity" },
    });
  }
  if (review.lifecycle_apply_failed > 0) {
    rows.push({
      key: "failed",
      labelKey: "home.part.failedActions",
      count: review.lifecycle_apply_failed,
      to: "/people",
      search: { review: "failed", status: "all" },
    });
  }
  const probationItem = items.find(item => item.id.startsWith("probation-") && (item.context?.review_count ?? 0) > 0);
  if (probationItem?.context?.review_count) {
    rows.push({
      key: "probation",
      labelKey: "home.worklist.probationEnding",
      count: probationItem.context.review_count,
      to: "/people",
      search: { status: "ACTIVE" },
    });
  }
  const contractCount = (review.contract_ended ?? 0) + (review.contract_ending_before ?? 0);
  if (contractCount > 0) {
    rows.push({
      key: "contract",
      labelKey: "home.worklist.contractEnding",
      count: contractCount,
      to: "/people",
      search: { review: review.contract_ended > 0 ? "contractPast" : "contractSoon" },
    });
  }
  return rows;
}
