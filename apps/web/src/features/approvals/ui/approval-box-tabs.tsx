// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { TabCount, TabNav } from "../../../ui/tabs/tabs";
import { tabClass } from "../../../ui/tabs/tab-class";
import type { ApprovalPage } from "../api";
import { APPROVAL_BOXES, type ApprovalBox } from "../domain/inbox";

/** One tab per box. Matched exactly: the pending box's search is empty, so a partial match would mark it current too. */
export function ApprovalBoxTabs({ box, q, source, counts }: { box: ApprovalBox; q?: string; source?: string; counts?: ApprovalPage["counts"] }) {
  return <TabNav label={t("approvals.tabs")} overflow="scroll">{APPROVAL_BOXES.map(id => <Link
    key={id} to="/approvals" search={{ box: id === "pending" ? undefined : id, q, source }} activeOptions={{ exact: true, includeSearch: true }}
    className={tabClass} aria-current={box === id ? "page" : undefined} resetScroll={false}
  >{t(`approvals.box.${id}`)}<TabCount>{counts?.[id]}</TabCount></Link>)}</TabNav>;
}
