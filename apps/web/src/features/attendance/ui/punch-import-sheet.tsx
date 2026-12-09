// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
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
  type AttendancePunchImportRowError,
} from "../api";
import s from "./attendance-console.module.css";

const ACCEPT: readonly Accept[] = [
  { mime: "text/csv", ext: ".csv" },
  { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ext: ".xlsx" },
];
const MAX_BYTES = 8 * 1024 * 1024;

async function fileToBase64(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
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

  const previewCmd = useCommand({
    run: async (_input: void, key) => {
      if (!file) throw new Error("missing_file");
      const content_base64 = await fileToBase64(file);
      const res = await importPunchBatch(
        {
          filename: file.name,
          content_base64,
          evidence_note: evidenceNote.trim() || undefined,
          dry_run: true,
        },
        key,
      );
      setPreview(res);
      setCommitted(null);
      return res;
    },
  });

  const commitCmd = useCommand({
    run: async (_input: void, key) => {
      if (!file) throw new Error("missing_file");
      const content_base64 = await fileToBase64(file);
      const res = await importPunchBatch(
        {
          filename: file.name,
          content_base64,
          evidence_note: evidenceNote.trim() || undefined,
          dry_run: false,
        },
        key,
      );
      setCommitted(res);
      onImported?.(res);
      return res;
    },
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: (res) =>
      t("attendance.punchImport.appliedReceipt", {
        saved: res.imported_cells,
        skipped: res.error_count,
      }),
  });

  const active = committed ?? preview;
  const pending = previewCmd.isPending || commitCmd.isPending;
  const error = commitCmd.error ?? previewCmd.error;
  const canCommit = Boolean(file && preview && preview.imported_cells > 0 && !committed);
  const commitBlockReason = !file
    ? t("attendance.punchImport.missingFile")
    : !preview
      ? t("attendance.punchImport.previewAction")
      : preview.imported_cells === 0
        ? t("attendance.punchImport.noMatched")
        : null;

  const handlePreview = () => {
    previewCmd.mutate(undefined);
  };

  const previewControl = file ? (
    <Button
      size="sm"
      variant="secondary"
      className={s.nowrap}
      disabled={pending}
      onClick={handlePreview}
    >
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
      onSubmit={() => {
        commitCmd.mutate(undefined);
      }}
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
        {!committed && preview && (
          <Receipt
            state="recorded"
            message={t("attendance.punchImport.previewReceipt", {
              parsed: preview.parsed_rows,
              matched: preview.imported_cells + preview.unchanged_cells,
              skipped: preview.error_count,
            })}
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
            ]}
          />
        )}
        {active && active.errors.length > 0 && (
          <RecordPaneSection title={t("attendance.punchImport.errorsTitle")}>
            <Table<AttendancePunchImportRowError>
              label={t("attendance.punchImport.errorsTitle")}
              rows={active.errors}
              rowId={(row) => `${row.row_number}-${row.code}`}
              columns={[
                { header: t("attendance.punchImport.errorRow"), card: "title", rowHeader: true, cell: (row) => row.row_number },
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
