// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Field } from "../../../ui/field/field";
import { TextInput } from "../../../ui/field/text-input";
import { FileDrop, type Accept } from "../../../ui/file-drop/file-drop";
import { StatRow } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { Table } from "../../../ui/table";
import {
  importPunchBatch,
  type AttendancePunchBatchImportReceipt,
  type AttendancePunchImportLongSpan,
  type AttendancePunchImportRowError,
  type AttendancePunchLongSpanKey,
} from "../api";
import s from "./attendance-console.module.css";

const ACCEPT: readonly Accept[] = [
  { mime: "text/csv", ext: ".csv" },
  { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ext: ".xlsx" },
];
const MAX_BYTES = 8 * 1024 * 1024;

type ErrorTableRow = AttendancePunchImportRowError & { rowKey: string };

const longSpanKey = (item: Pick<AttendancePunchImportLongSpan, "employee_id" | "work_date">) =>
  `${item.employee_id}:${item.work_date}`;

const toLongSpanPayload = (keys: ReadonlySet<string>): AttendancePunchLongSpanKey[] =>
  [...keys].sort().flatMap((entry) => {
    const idx = entry.indexOf(":");
    return idx > 0 ? [{ employee_id: entry.slice(0, idx), work_date: entry.slice(idx + 1) }] : [];
  });

const isCommittedReceipt = (res: AttendancePunchBatchImportReceipt): boolean =>
  Boolean(res.committed && res.batch_id && res.error_count === 0);

async function fileToBase64(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

export function PunchImportSheet({
  onClose,
  onImported,
}: {
  onClose: () => void;
  onImported?: (receipt: AttendancePunchBatchImportReceipt) => void;
}) {
  const [file, setFile] = useState<File | null>(null);
  const [evidenceNote, setEvidenceNote] = useState("");
  const [preview, setPreview] = useState<AttendancePunchBatchImportReceipt | null>(null);
  const [committed, setCommitted] = useState<AttendancePunchBatchImportReceipt | null>(null);
  const [refusedCommit, setRefusedCommit] = useState<AttendancePunchBatchImportReceipt | null>(null);
  const [confirmedLongSpans, setConfirmedLongSpans] = useState<Set<string>>(() => new Set());

  const runImport = async (dry_run: boolean, key: string) => {
    if (!file) throw new Error("missing_file");
    const confirmed = toLongSpanPayload(confirmedLongSpans);
    return importPunchBatch(
      {
        filename: file.name,
        content_base64: await fileToBase64(file),
        evidence_note: evidenceNote.trim() || undefined,
        dry_run,
        ...(confirmed.length > 0 ? { confirmed_long_spans: confirmed } : {}),
      },
      key,
    );
  };

  const previewCmd = useCommand({
    run: async (_input: void, key) => {
      const res = await runImport(true, key);
      setPreview(res);
      setCommitted(null);
      setRefusedCommit(null);
      const returned = new Set((res.long_spans ?? []).map(longSpanKey));
      setConfirmedLongSpans((prev) => {
        const next = new Set<string>();
        for (const k of prev) if (returned.has(k)) next.add(k);
        for (const item of res.long_spans ?? []) if (item.confirmed) next.add(longSpanKey(item));
        return next;
      });
      return res;
    },
  });

  const commitCmd = useCommand({
    run: async (_input: void, key) => {
      const res = await runImport(false, key);
      if (isCommittedReceipt(res)) {
        setCommitted(res);
        setRefusedCommit(null);
        onImported?.(res);
      } else {
        setCommitted(null);
        setRefusedCommit(res);
        setPreview(res);
      }
      return res;
    },
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: (res) =>
      isCommittedReceipt(res)
        ? t("attendance.punchImport.appliedReceipt", { saved: res.imported_cells, skipped: res.error_count })
        : res.error_count > 0
          ? t("attendance.punchImport.refusedReceipt", { errors: res.error_count })
          : t("attendance.punchImport.noChangesApplied"),
  });

  const active = committed ?? refusedCommit ?? preview;
  const pending = previewCmd.isPending || commitCmd.isPending;
  const error = commitCmd.error ?? previewCmd.error;
  const previewLongSpans = preview?.long_spans ?? [];
  const declaredKept = active?.declared_kept ?? [];
  const unconfirmedLongSpans = previewLongSpans.filter((item) => !confirmedLongSpans.has(longSpanKey(item)));
  const onlyLongSpanErrors =
    Boolean(preview && preview.error_count > 0) &&
    (preview?.errors ?? []).every((row) => row.code === "span_too_long");

  const canCommit = Boolean(
    file && preview && preview.error_count === 0 && preview.imported_cells > 0 && unconfirmedLongSpans.length === 0 && !committed,
  );
  const commitBlockReason = !file
    ? t("attendance.punchImport.missingFile")
    : !preview
      ? t("attendance.punchImport.previewAction")
      : unconfirmedLongSpans.length > 0
        ? t("attendance.punchImport.confirmLongSpansFirst", { count: unconfirmedLongSpans.length })
        : preview.error_count > 0 && onlyLongSpanErrors
          ? t("attendance.punchImport.repreviewLongSpans")
          : preview.error_count > 0
            ? t("attendance.punchImport.resolveErrorsFirst", { count: preview.error_count })
            : preview.imported_cells === 0
              ? t("attendance.punchImport.noMatched")
              : null;

  const errorRows: ErrorTableRow[] = (active?.errors ?? []).map((row, idx) => ({
    ...row,
    rowKey: `${row.row_number}-${row.code}-${idx}`,
  }));

  const handlePreview = () => {
    previewCmd.mutate(undefined);
  };

  const previewControl = file ? (
    <Button size="sm" variant="secondary" className={s.nowrap} disabled={pending} onClick={handlePreview}>
      {t("attendance.punchImport.previewAction")}
    </Button>
  ) : (
    <DisabledReason
      layout="inline"
      reason={t("attendance.punchImport.missingFile")}
      control={(props) => (
        <Button {...props} size="sm" variant="secondary" className={s.nowrap}>
          {t("attendance.punchImport.previewAction")}
        </Button>
      )}
    />
  );

  return (
    <Composer
      open
      size="lg"
      title={t("attendance.punchImport.title")}
      subtitle={t("attendance.punchImport.subtitle")}
      action={{ kind: "attendancePunchImport", mode: "apply" }}
      consequence={t("attendance.punchImport.consequence")}
      pending={pending}
      error={error}
      dirty={Boolean(file && !committed)}
      notice={error ? <CommandError error={error} /> : undefined}
      onClose={onClose}
      secondary={previewControl}
      blocked={
        canCommit
          ? undefined
          : {
              reason:
                commitBlockReason ??
                t("attendance.punchImport.appliedReceipt", {
                  saved: committed?.imported_cells ?? 0,
                  skipped: committed?.error_count ?? 0,
                }),
            }
      }
      onSubmit={() => commitCmd.mutate(undefined)}
    >
      <div className={s.paneBody}>
        <FileDrop
          label={t("attendance.punchImport.fileLabel")}
          accept={ACCEPT}
          maxBytes={MAX_BYTES}
          onFiles={(files) => {
            setFile(files[0] ?? null);
            setPreview(null);
            setCommitted(null);
            setRefusedCommit(null);
            setConfirmedLongSpans(new Set());
          }}
        >
          {file ? <span className="muted">{file.name}</span> : undefined}
        </FileDrop>
        <Field label={t("attendance.punchImport.noteLabel")} required={false}>
          {(props) => (
            <TextInput
              {...props}
              value={evidenceNote}
              placeholder={t("attendance.punchImport.notePlaceholder")}
              maxLength={200}
              onChange={(e) => setEvidenceNote(e.target.value)}
            />
          )}
        </Field>
        {committed && (
          <Receipt
            state="recorded"
            message={t("attendance.punchImport.appliedReceipt", {
              saved: committed.imported_cells,
              skipped: committed.error_count,
            })}
          />
        )}
        {!committed && refusedCommit && (
          <Banner tone="danger" live="assertive">
            {refusedCommit.error_count > 0
              ? t("attendance.punchImport.refusedReceipt", { errors: refusedCommit.error_count })
              : t("attendance.punchImport.noChangesApplied")}
          </Banner>
        )}
        {!committed && !refusedCommit && preview && (
          <Banner tone={preview.error_count > 0 ? "warn" : "info"} live="polite">
            {t("attendance.punchImport.previewReceipt", {
              parsed: preview.parsed_rows,
              matched: preview.imported_cells + preview.unchanged_cells,
              skipped: preview.error_count,
            })}
          </Banner>
        )}
        {!committed && previewLongSpans.length > 0 && (
          <Checks
            label={t("attendance.punchImport.longSpansTitle")}
            items={previewLongSpans.map((item) => ({
              id: longSpanKey(item),
              label: t("attendance.punchImport.longSpanItem", {
                employee: item.employee_number ?? item.employee_id.slice(0, 8),
                date: item.work_date,
                value: item.value,
                span: item.span_minutes,
                threshold: item.threshold_minutes,
                rows: item.source_rows.join(", "),
              }),
            }))}
            value={[...confirmedLongSpans]}
            onChange={(next) => setConfirmedLongSpans(new Set(next))}
            isDisabled={pending}
          />
        )}
        {active && (
          <StatRow
            label={t("attendance.punchImport.title")}
            items={[
              { key: "parsed", label: t("attendance.punchImport.parsedRows"), value: active.parsed_rows },
              { key: "matched", label: t("attendance.punchImport.matchedCells"), value: active.imported_cells + active.unchanged_cells, tone: "ok" },
              { key: "saved", label: t("attendance.punchImport.savedCells"), value: active.imported_cells, tone: active.imported_cells > 0 ? "ok" : undefined },
              { key: "skipped", label: t("attendance.punchImport.skippedRows"), value: active.error_count, tone: active.error_count > 0 ? "warn" : undefined },
              // Punches never replace hours someone typed: those days keep them.
              ...(declaredKept.length > 0 ? [{ key: "kept", label: t("attendance.punchImport.declaredKept"), value: declaredKept.length }] : []),
            ]}
          />
        )}
        {declaredKept.length > 0 && (
          <RecordPaneSection title={t("attendance.punchImport.declaredKept")}>
            <Table<(typeof declaredKept)[number]>
              label={t("attendance.punchImport.declaredKept")}
              rows={declaredKept}
              rowId={(row) => `${row.employee_id}-${row.work_date}`}
              columns={[
                { header: t("attendance.col.person"), card: "title", rowHeader: true, cell: (row) => row.employee_number ?? row.employee_id.slice(0, 8) },
                { header: t("attendance.col.date"), card: "fact", cell: (row) => row.work_date },
                { header: t("attendance.punchImport.keptPunches"), card: "fact", cell: (row) => row.value },
                { header: t("attendance.punchImport.errorRow"), card: "fact", cell: (row) => row.source_rows.join(", ") },
              ]}
            />
          </RecordPaneSection>
        )}
        {errorRows.length > 0 && (
          <RecordPaneSection title={t("attendance.punchImport.errorsTitle")}>
            <Table<ErrorTableRow>
              label={t("attendance.punchImport.errorsTitle")}
              rows={errorRows}
              rowId={(row) => row.rowKey}
              columns={[
                {
                  header: t("attendance.punchImport.errorRow"),
                  card: "title",
                  rowHeader: true,
                  cell: (row) => (row.source_rows && row.source_rows.length > 1 ? row.source_rows.join(", ") : row.row_number),
                },
                { header: t("attendance.punchImport.errorCode"), card: "status", cell: (row) => row.code },
                { header: t("attendance.punchImport.errorMessage"), card: "fact", cell: (row) => row.message },
              ]}
            />
          </RecordPaneSection>
        )}
      </div>
    </Composer>
  );
}
