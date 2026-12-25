// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { TextInput } from "../../../ui/field/text-input";
import { FileDrop, type Accept } from "../../../ui/file-drop/file-drop";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { Table } from "../../../ui/table";
import {
  importPunchBatch,
  type AttendancePunchBatchImportReceipt,
  type AttendancePunchImportLongSpan,
  type AttendancePunchImportRowError,
  type AttendancePunchLongSpanKey,
} from "../api";
import { duration } from "../domain/minutes";
import { heldRowText, refusalText } from "../present";
import s from "./attendance-console.module.css";
import { PunchImportKept } from "./punch-import-kept";

const ACCEPT: readonly Accept[] = [
  { mime: "text/csv", ext: ".csv" },
  { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ext: ".xlsx" },
];
const MAX_BYTES = 8 * 1024 * 1024;

type HeldRow = AttendancePunchImportRowError & { rowKey: string };

const sourceRows = (row: AttendancePunchImportRowError) => (row.source_rows.length > 0 ? row.source_rows : [row.row_number]);
/** The rows to correct in the file. An unusually long shift is confirmed here instead. */
const heldRows = (receipt: AttendancePunchBatchImportReceipt | null): HeldRow[] =>
  (receipt?.errors ?? []).filter((row) => row.code !== "span_too_long").map((row, i) => ({ ...row, rowKey: `${row.row_number}-${row.code}-${i}` }));
const refusedText = (receipt: AttendancePunchBatchImportReceipt) =>
  t(receipt.error_count > 0 ? "attendance.punchImport.refusedReceipt" : "attendance.punchImport.noChangesApplied");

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

  const runImport = async (file: File, dry_run: boolean, key: string) => {
    const confirmed = dry_run ? [] : toLongSpanPayload(confirmedLongSpans);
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
    run: async (chosen: File, key) => {
      const res = await runImport(chosen, true, key);
      setPreview(res);
      return res;
    },
  });

  const commitCmd = useCommand({
    run: async (chosen: File, key) => {
      const res = await runImport(chosen, false, key);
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
      isCommittedReceipt(res) ? t("attendance.punchImport.appliedReceipt", { saved: res.imported_cells }) : refusedText(res),
  });

  const active = committed ?? refusedCommit ?? preview;
  const pending = previewCmd.isPending || commitCmd.isPending;
  const error = commitCmd.error ?? previewCmd.error;
  const longSpans = preview?.long_spans ?? [];
  const unconfirmed = longSpans.some((item) => !confirmedLongSpans.has(longSpanKey(item)));
  const held = heldRows(active);
  const heldCount = new Set(held.flatMap(sourceRows)).size;
  const kept = active?.declared_kept ?? [];
  const ready = (active?.parsed_rows ?? 0) - new Set(kept.flatMap((day) => day.source_rows)).size;
  const notes = [
    ...(active?.unread_columns ? [t("attendance.punchImport.unreadColumns", { columns: active.unread_columns.join(", ") })] : []),
    ...(!committed && active && active.unnamed_rows > 0 ? [t("attendance.import.unnamedRows", { rows: active.unnamed_rows })] : []),
  ];
  // The preview leaves out a long shift nobody has confirmed yet; saving it judges it again.
  const changes = Boolean(preview && (preview.imported_cells > 0 || longSpans.some((item) => !item.confirmed)));
  const canCommit = changes && held.length === 0 && !unconfirmed;
  const blockReason = t(
    previewCmd.isPending ? "attendance.punchImport.reading"
      : !preview ? "attendance.punchImport.missingFile"
        : held.length > 0 ? "attendance.punchImport.correctFile"
          : unconfirmed ? "attendance.punchImport.confirmLongSpansFirst"
            : "attendance.punchImport.noMatched",
  );

  return (
    <Composer
      open
      size="lg"
      title={t("attendance.punchImport.title")}
      action={{ kind: "attendancePunchImport", mode: "apply" }}
      pending={pending}
      error={error}
      dirty={Boolean(file && !committed)}
      notice={error ? <CommandError error={error} own={refusalText} /> : undefined}
      onClose={onClose}
      recovery={committed ? <Button onClick={onClose}>{t("composer.dismiss")}</Button> : undefined}
      blocked={canCommit ? undefined : { reason: blockReason }}
      onSubmit={() => { if (file) commitCmd.mutate(file); }}
    >
      <div className={s.paneBody}>
        <FileDrop
          label={t("attendance.punchImport.fileLabel")}
          accept={ACCEPT}
          maxBytes={MAX_BYTES}
          busy={previewCmd.isPending ? t("attendance.punchImport.reading") : undefined}
          onFiles={([chosen]) => {
            if (!chosen) return;
            setFile(chosen);
            setPreview(null);
            setCommitted(null);
            setRefusedCommit(null);
            setConfirmedLongSpans(new Set());
            commitCmd.reset();
            previewCmd.mutate(chosen);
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
        {committed ? (
          <Banner tone="ok" live="polite">{t("attendance.punchImport.appliedReceipt", { saved: committed.imported_cells })}</Banner>
        ) : refusedCommit ? (
          <Banner tone="danger" live="assertive">{refusedText(refusedCommit)}</Banner>
        ) : preview && (heldCount > 0 || canCommit) && (
          <Banner tone={heldCount > 0 ? "warn" : "info"} live="polite">
            {heldCount > 0 ? t("attendance.punchImport.foundHeld", { rows: preview.parsed_rows, held: heldCount })
              : kept.length > 0 ? t("attendance.punchImport.foundSome", { rows: preview.parsed_rows, ready })
                : t("attendance.punchImport.foundReady", { rows: preview.parsed_rows })}
          </Banner>
        )}
        {notes.length > 0 && <p className="muted">{notes.join(" · ")}</p>}
        {!committed && longSpans.length > 0 && (
          <Checks
            label={t("attendance.punchImport.longSpansTitle")}
            items={longSpans.map((item) => ({
              id: longSpanKey(item),
              label: t("attendance.punchImport.longSpanItem", {
                employee: [item.employee_number, item.employee_name].filter(Boolean).join(" "),
                date: item.work_date,
                value: item.value,
                span: duration(item.span_minutes),
                threshold: duration(item.threshold_minutes),
                rows: item.source_rows.join(", "),
              }),
            }))}
            value={[...confirmedLongSpans]}
            onChange={(next) => setConfirmedLongSpans(new Set(next))}
            isDisabled={pending}
          />
        )}
        <PunchImportKept rows={kept} />
        {held.length > 0 && (
          <RecordPaneSection title={t("attendance.punchImport.errorsTitle")}>
            <Table<HeldRow>
              label={t("attendance.punchImport.errorsTitle")}
              rows={held}
              rowId={(row) => row.rowKey}
              columns={[
                { header: t("attendance.punchImport.errorRow"), card: "title", rowHeader: true, cell: (row) => sourceRows(row).join(", ") },
                { header: t("attendanceRecords.grid.number"), card: "fact", cell: (row) => row.employee_number },
                { header: t("attendanceRecords.grid.name"), card: "fact", cell: (row) => row.employee_name },
                { header: t("attendance.punchImport.errorMessage"), card: "fact", cell: heldRowText },
              ]}
            />
          </RecordPaneSection>
        )}
      </div>
    </Composer>
  );
}
