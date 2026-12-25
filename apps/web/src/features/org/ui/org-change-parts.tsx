// SPDX-License-Identifier: LicenseRef-Proprietary
import { X } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { IconButton } from "../../../ui/button/button";
import { WholeDates } from "../../../ui/whole-dates";
import { TimelineLanes } from "../../../ui/timeline-lanes/timeline-lanes";
import { foundText } from "../../../reference/org/domain/found";
import { OtherChanges } from "../../../reference/org/ui/other-changes";
import { historyLines, type Names } from "../present";
import { ChangeNextStep } from "./change-next-step";
import { DraftEditor } from "./draft-editor";
import type { useOrgChangeRecord } from "./use-org-change-record";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];

/** What the last command recorded, beside the next step it leads to, with the way back; it never covers or moves the document. */
export function OrgChangeReceipt({ receipt, onClose }: { receipt: NonNullable<ReturnType<typeof useOrgChangeRecord>["note"]>; onClose: () => void }) {
  return (
    <Banner id="change-receipt" tabIndex={-1} tone={receipt.tone ?? "ok"} live="polite" placement="page" actions={<IconButton label={t("orgChange.receipt.close")} onClick={onClose}><X size={16} aria-hidden /></IconButton>}>
      <div className={css.bar}><strong><WholeDates>{foundText(receipt.message, receipt.found)}</WholeDates></strong><OtherChanges found={receipt.found} />{receipt.actions}</div>
    </Banner>
  );
}

export function OrgChangeHistoryTimeline({ events }: { events: Detail["events"] }) {
  return (
    <TimelineLanes
      // Counted from the oldest, so that a page that is open stays where it is when a new entry arrives.
      items={historyLines(events).map((line, i, all) => ({ key: `${all.length - i}`, ...line }))}
      empty={t("orgChange.history.empty")}
    />
  );
}

export function OrgChangeNotices({
  unsentCount,
  leftDraftAt,
}: {
  unsentCount: number;
  leftDraftAt?: string | null;
}) {
  return (
    <>
      {unsentCount > 0 && <Banner tone="danger">{t("orgChange.unsent", { count: unsentCount })}</Banner>}
      {leftDraftAt && <output>{t("orgChange.edit.submittedElsewhere", { time: fmtDateTime(leftDraftAt) })}</output>}
    </>
  );
}

export function OrgChangeNextStep({
  d,
  st,
  n,
  refetch,
  flat,
}: {
  d: Detail;
  st: ReturnType<typeof useOrgChangeRecord>;
  n: Names;
  refetch: () => Promise<{ data?: Detail }>;
  flat?: boolean;
}) {
  return (
    <ChangeNextStep
      d={d}
      s={st.s!}
      title={st.title}
      n={n}
      today={st.today}
      report={st.report}
      checking={st.checking}
      first={st.planned?.[0]}
      hold={Boolean(st.note?.hold)}
      editor={
        st.editing && (
          <DraftEditor
            d={d}
            refetch={refetch}
            onSaved={() => st.preflight.mutate(undefined)}
            onNote={st.show}
            onClose={() => st.setEditing(false)}
          />
        )
      }
      refetch={refetch}
      onNote={st.show}
      onReopen={st.clear}
      onEdit={() => st.setEditing(true)}
      onPreflight={() => st.preflight.mutate(undefined)}
      flat={flat}
    />
  );
}
