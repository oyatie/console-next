// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { csvCell } from "../../../lib/csv-cell";
import { saveFile } from "../../../lib/download";
import { announce } from "../../../lib/react/announce";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { CommandError } from "../../../lib/react/command-error";
import { ApiError } from "../../../reference/authz/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Field } from "../../../ui/field/field";
import { TextInput } from "../../../ui/field/text-input";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RegisterSheetStack } from "../../../ui/patterns/register-totals-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { Sheet } from "../../../ui/sheet/sheet";
import { Tabs } from "../../../ui/tabs/tabs";
import {
  downloadPayrollBankTransfer,
  downloadPayrollWageLedger,
  exportRefusal,
  fetchPayrollBankTransfer,
  fetchPayrollWageLedger,
  type PayrollBankTransferBatch,
  type PayrollWageLedgerReport,
} from "../api";
import {
  buildRunCsvMatrix,
  type PayrollLineSummary,
  type PayrollRunDetail,
} from "../domain/run-register";
import { buildRunCsvHeader } from "../present";
import { useExportAccess } from "./use-export-access";
import { BankTransferPreview, WageLedgerPreview } from "./run-exports-panels";

type ExportTab = "wageLedger" | "bankTransfer" | "registerCsv";
const EXPORT_READY_STATUSES = new Set(["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID", "ISSUED"]);
const LEDGER_NEED = operationAccess["GET /api/v1/payroll/runs/{id}/wage-ledger"];
const BANK_NEED = operationAccess["GET /api/v1/payroll/runs/{id}/bank-transfer-export"];
// The file carries account numbers: the bank export grant on top of what the masked preview needs.
const BANK_FILE_NEED = { allOf: [...BANK_NEED.allOf, { domain: "bank", level: "export", tenant: true, scopes: ["TENANT"] }] } as const;

export function RunExportsSheet({
  detail,
  entityLabel,
  groupLabel,
  visibleLines,
  onClose,
}: {
  detail?: PayrollRunDetail;
  entityLabel: string;
  groupLabel?: string;
  visibleLines: readonly PayrollLineSummary[];
  onClose: () => void;
}) {
  const [tab, setTab] = useState<ExportTab>("wageLedger");
  const [purpose, setPurpose] = useState("");
  // The purpose a file was already taken for.
  const [taken, setTaken] = useState("");
  const [ledger, setLedger] = useState<PayrollWageLedgerReport | null>(null);
  const [bankBatch, setBankBatch] = useState<PayrollBankTransferBatch | null>(null);
  const [receiptName, setReceiptName] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<unknown>(null);
  // The bank file last asked for: a refusal naming an earlier file offers that file again, replacing it.
  const [bankKind, setBankKind] = useState<"bankCsv" | "bankXlsx">("bankCsv");
  const { serverBlock, registerBlock } = useExportAccess();

  const runId = detail?.run.id ?? "";
  const exportReady = Boolean(detail && EXPORT_READY_STATUSES.has(detail.run.status));
  // A file already with the bank is never issued again: what remains is a copy marked as one.
  const submitted = detail?.disbursement?.status === "SUBMITTED_TO_BANK" || detail?.disbursement?.status === "PAID";
  const refusal = error instanceof ApiError ? error.code : null;
  const trimmedPurpose = purpose.trim();
  const hasPurpose = trimmedPurpose.length >= 2 && Boolean(runId);

  const runPreview = async (target: "wageLedger" | "bankTransfer") => {
    setPending(true);
    setError(null);
    try {
      if (target === "wageLedger") {
        setLedger(await fetchPayrollWageLedger(runId, trimmedPurpose));
      } else {
        setBankBatch(await fetchPayrollBankTransfer(runId, trimmedPurpose));
      }
    } catch (err) {
      setError(err);
    } finally {
      setPending(false);
    }
  };

  const runDownload = async (kind: "ledgerCsv" | "ledgerXlsx" | "bankCsv" | "bankXlsx", mode?: "copy" | "replace") => {
    setPending(true);
    setError(null);
    if (kind === "bankCsv" || kind === "bankXlsx") setBankKind(kind);
    try {
      const result =
        kind === "ledgerCsv"
          ? await downloadPayrollWageLedger(runId, "csv", trimmedPurpose)
          : kind === "ledgerXlsx"
            ? await downloadPayrollWageLedger(runId, "xlsx", trimmedPurpose)
            : await downloadPayrollBankTransfer(runId, kind === "bankXlsx" ? "xlsx" : "csv", trimmedPurpose, mode);
      saveFile(result.blob, result.filename);
      setReceiptName(result.filename);
      setTaken(purpose);
      announce(t("payroll.exports.downloaded", { filename: result.filename }));
    } catch (err) {
      // The accounts changed under the list read: it is read again before another file.
      if (err instanceof ApiError && err.code === "bank_accounts_changed") setBankBatch(null);
      setError(err);
    } finally {
      setPending(false);
    }
  };

  const downloadRegisterCsv = () => {
    const header = buildRunCsvHeader();
    const rows = [header, ...buildRunCsvMatrix(visibleLines)].map((row) => row.map(csvCell).join(","));
    const blob = new Blob([`\uFEFF${rows.join("\n")}`], { type: "text/csv;charset=utf-8" });
    saveFile(blob, `payroll-${detail?.run.attribution_month ?? "run"}.csv`);
    onClose();
  };

  const guardedButton = (label: string, variant: "primary" | "secondary", disabledReason: string | null, onPress: () => void) =>
    disabledReason ? (
      <DisabledReason
        layout="inline"
        reason={disabledReason}
        control={(props) => <Button {...props} size="sm" variant={variant}>{label}</Button>}
      />
    ) : (
      <Button size="sm" variant={variant} disabled={pending} onClick={onPress}>{label}</Button>
    );

  const purposeBlock = !hasPurpose ? t("payroll.exports.purposeRequired") : null;
  const ledgerBlock = serverBlock(LEDGER_NEED) ?? (!exportReady ? t("payroll.exports.ledger.approvedOnly") : purposeBlock);
  const bankBlock = serverBlock(BANK_NEED) ?? (!exportReady ? t("payroll.exports.bank.approvedOnly") : purposeBlock);
  const bankFileBlock = serverBlock(BANK_FILE_NEED) ?? bankBlock;

  return (
    <Sheet
      open
      size="lg"
      title={t("payroll.exports.title")}
      consequence={t("payroll.exports.consequence")}
      pending={pending}
      dirty={purpose !== taken}
      notice={error ? <CommandError error={error} own={exportRefusal} /> : undefined}
      onClose={onClose}
      actions={<Button onClick={onClose}>{t("uiSheet.close")}</Button>}
    >
      <RegisterSheetStack>
        {receiptName && <Receipt state="recorded" message={t("payroll.exports.downloaded", { filename: receiptName })} />}
        {tab !== "registerCsv" && (
          <Field label={t("payroll.exports.purposeLabel")} required>
            {(control) => (
              <TextInput
                {...control}
                value={purpose}
                placeholder={t("payroll.exports.purposePlaceholder")}
                maxLength={200}
                onChange={(e) => setPurpose(e.target.value)}
              />
            )}
          </Field>
        )}
        <Tabs
          label={t("payroll.exports.tabsLabel")}
          selected={tab}
          onSelect={(next) => setTab(next as ExportTab)}
          items={[
            { id: "wageLedger", label: t("payroll.exports.tab.wageLedger") },
            { id: "bankTransfer", label: t("payroll.exports.tab.bankTransfer") },
            { id: "registerCsv", label: t("payroll.exports.tab.registerCsv") },
          ]}
        >
          {(id) => {
            if (id === "wageLedger") {
              return (
                <RegisterSheetStack>
                  {!exportReady && <Banner tone="warn">{t("payroll.exports.ledger.approvedOnly")}</Banner>}
                  <div className="row">
                    {guardedButton(t("payroll.exports.loadPreview"), "secondary", ledgerBlock, () => void runPreview("wageLedger"))}
                    {guardedButton(t("payroll.exports.downloadCsv"), "primary", ledgerBlock, () => void runDownload("ledgerCsv"))}
                    {guardedButton(t("payroll.exports.downloadXlsx"), "secondary", ledgerBlock, () => void runDownload("ledgerXlsx"))}
                    {ledger && (
                      <Button size="sm" variant="secondary" onClick={() => void chunk(import("./run-ledger-print")).then(m => m.printWageLedger(ledger))}>
                        {t("payroll.exports.printLedger")}
                      </Button>
                    )}
                  </div>
                  {ledger && <WageLedgerPreview report={ledger} />}
                </RegisterSheetStack>
              );
            }
            if (id === "bankTransfer") {
              return (
                <RegisterSheetStack>
                  {!exportReady && <Banner tone="warn">{t("payroll.exports.bank.approvedOnly")}</Banner>}
                  <div className="row">
                    {guardedButton(t("payroll.exports.loadPreview"), "secondary", bankBlock, () => void runPreview("bankTransfer"))}
                    {submitted ? <>
                      {guardedButton(t("payroll.exports.bank.copyCsv"), "secondary", bankFileBlock, () => void runDownload("bankCsv", "copy"))}
                      {guardedButton(t("payroll.exports.bank.copyXlsx"), "secondary", bankFileBlock, () => void runDownload("bankXlsx", "copy"))}
                    </> : <>
                      {guardedButton(t("payroll.exports.downloadCsv"), "primary", bankFileBlock, () => void runDownload("bankCsv"))}
                      {guardedButton(t("payroll.exports.downloadXlsx"), "secondary", bankFileBlock, () => void runDownload("bankXlsx"))}
                    </>}
                    {refusal === "bank_transfer_file_recorded" && guardedButton(t("payroll.exports.bank.replace"), "secondary", bankFileBlock, () => void runDownload(bankKind, "replace"))}
                  </div>
                  {bankBatch && <BankTransferPreview batch={bankBatch} />}
                </RegisterSheetStack>
              );
            }
            return (
              <RegisterSheetStack>
                <KeyValue
                  readOnly
                  items={[
                    { key: "group", label: t("payroll.group"), value: groupLabel ?? entityLabel },
                    { key: "entity", label: t("payroll.entity"), value: entityLabel },
                    { key: "month", label: t("payroll.create.month"), value: detail?.run.attribution_month ?? "—" },
                    { key: "rows", label: t("payroll.run.statTarget"), value: t("payroll.run.personCount", { count: visibleLines.length }) },
                  ]}
                />
                <div className="row">
                  {guardedButton(t("payroll.run.exportDownload"), "primary", registerBlock, downloadRegisterCsv)}
                </div>
              </RegisterSheetStack>
            );
          }}
        </Tabs>
      </RegisterSheetStack>
    </Sheet>
  );
}
