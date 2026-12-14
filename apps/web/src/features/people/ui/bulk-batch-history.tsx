// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime, fmtNumber } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { LIFECYCLE_EVENT, actor, label } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { useReasonCodesReady } from "../../../lib/reason-codes";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { Table } from "../../../ui/table";
import { bulkLifecycleBatchesQuery, type BulkLifecycleBatch } from "../api/bulk-history";

const BulkRescind = lazy(() => chunk(import("./bulk-rescind")).then((m) => ({ default: m.BulkRescind })));

const STATUS_TONE: Record<BulkLifecycleBatch["status"], "ok" | "info" | "neutral" | "warn" | "danger"> = {
  APPLIED: "ok",
  SCHEDULED: "info",
  VOIDED: "neutral",
  PARTIAL: "warn",
  FAILED: "danger",
};

/** Bulk appointment batch history table with governed void (rescind) confirmation. */
export function BulkBatchHistory({ onRescinded }: { onRescinded?: (message: string) => void }) {
  const batches = useQuery(bulkLifecycleBatchesQuery());
  const [voiding, setVoiding] = useState<BulkLifecycleBatch | null>(null);
  const rescindReady = useReasonCodesReady(voiding ? "lifecycle_cancel" : null);

  return (
    <section aria-labelledby="bulk-batch-history-title">
      <PaneHead title={t("people.bulkHistory.title")} titleId="bulk-batch-history-title" />
      <QueryState q={batches} layout="list">
        {(data) =>
          data.items.length === 0 ? (
            <div className="muted t-sm">{t("people.bulkHistory.empty")}</div>
          ) : (
            <Table
              label={t("people.bulkHistory.title")}
              rows={data.items}
              rowId={(b) => b.batch_id}
              columns={[
                {
                  header: t("people.bulkHistory.col.effectiveDate"),
                  cell: (b) => <bdi className="num">{fmtDate(b.effective_date)}</bdi>,
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.kind"),
                  cell: (b) => <b>{label(LIFECYCLE_EVENT, b.event_type)}</b>,
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.status"),
                  cell: (b) => (
                    <Chip tone={STATUS_TONE[b.status]}>
                      {t(`people.bulkHistory.status.${b.status}`)}
                    </Chip>
                  ),
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.counts"),
                  cell: (b) => (
                    <bdi className="num">
                      {t("people.bulkHistory.counts", {
                        total: fmtNumber(b.total_count),
                        active: fmtNumber(b.applied_count + b.scheduled_count),
                        voided: fmtNumber(b.voided_count),
                      })}
                    </bdi>
                  ),
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.creator"),
                  cell: (b) => <bdi>{actor(b.created_by_name)}</bdi>,
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.recordedAt"),
                  cell: (b) => (
                    <time className="num muted" dateTime={b.created_at}>
                      {fmtDateTime(b.created_at)}
                    </time>
                  ),
                  fit: true,
                },
                {
                  header: t("people.bulkHistory.col.action"),
                  cell: (b) =>
                    b.voidable ? (
                      <Button size="sm" variant="ghost" onClick={() => setVoiding(b)}>
                        {t("people.bulkHistory.void")}
                      </Button>
                    ) : (
                      <bdi className="muted t-xs">
                        {b.void_blocked_reason === "already_voided"
                          ? t("people.bulkHistory.status.VOIDED")
                          : t("people.bulkHistory.notVoidable")}
                      </bdi>
                    ),
                  fit: true,
                },
              ]}
            />
          )
        }
      </QueryState>
      {voiding && rescindReady ? (
        <Suspense fallback={null}>
          <BulkRescind
            batchId={voiding.batch_id}
            count={voiding.applied_count + voiding.scheduled_count}
            onClose={() => setVoiding(null)}
            onDone={(count) => {
              setVoiding(null);
              onRescinded?.(t("bulk.rescind.done", { count }));
            }}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
