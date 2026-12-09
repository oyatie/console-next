// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { csvCell } from "../../../lib/csv-cell";
import { saveFile } from "../../../lib/download";
import { announce } from "../../../lib/react/announce";
import { CommandError } from "../../../lib/react/command-error";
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
  downloadPayrollBankTransferCsv,
  downloadPayrollGlJournalCsv,
  downloadPayrollWageLedger,
  fetchPayrollBankTransfer,
  fetchPayrollGlJournal,
  fetchPayrollWageLedger,
  type PayrollBankTransferBatch,
  type PayrollGlJournalReport,
  type PayrollWageLedgerReport,
} from "../api";
import {
  buildRunCsvMatrix,
  type PayrollLineSummary,
  type PayrollRunDetail,
} from "../domain/run-register";
import { buildRunCsvHeader } from "../present";
import { BankTransferPreview, GlJournalPreview, WageLedgerPreview } from "./run-exports-panels";

type ExportTab = "wageLedger" | "bankTransfer" | "glJournal" | "registerCsv";
const BANK_READY_STATUSES = new Set(["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID", "ISSUED"]);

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
  const [ledger, setLedger] = useState<PayrollWageLedgerReport | null>(null);
  const [bankBatch, setBankBatch] = useState<PayrollBankTransferBatch | null>(null);
  const [glReport, setGlReport] = useState<PayrollGlJournalReport | null>(null);
  const [receiptName, setReceiptName] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const runId = detail?.run.id ?? "";
  const bankAllowed = Boolean(detail && BANK_READY_STATUSES.has(detail.run.status));
  const trimmedPurpose = purpose.trim();
  const hasPurpose = trimmedPurpose.length >= 2 && Boolean(runId);

  const runPreview = async (target: "wageLedger" | "bankTransfer" | "glJournal") => {
    setPending(true);
    setError(null);
    try {
      if (target === "wageLedger") {
        setLedger(await fetchPayrollWageLedger(runId, trimmedPurpose));
      } else if (target === "bankTransfer") {
        setBankBatch(await fetchPayrollBankTransfer(runId, trimmedPurpose));
      } else {
        setGlReport(await fetchPayrollGlJournal(runId, trimmedPurpose));
      }
    } catch (err) {
      setError(err);
    } finally {
      setPending(false);
    }
  };

  const runDownload = async (kind: "ledgerCsv" | "ledgerXlsx" | "bankCsv" | "glCsv") => {
    setPending(true);
    setError(null);
    try {
      const result =
        kind === "ledgerCsv"
          ? await downloadPayrollWageLedger(runId, "csv", trimmedPurpose)
          : kind === "ledgerXlsx"
            ? await downloadPayrollWageLedger(runId, "xlsx", trimmedPurpose)
            : kind === "bankCsv"
              ? await downloadPayrollBankTransferCsv(runId, trimmedPurpose)
              : await downloadPayrollGlJournalCsv(runId, trimmedPurpose);
      saveFile(result.blob, result.filename);
      setReceiptName(result.filename);
      announce(t("payroll.exports.downloaded", { filename: result.filename }));
    } catch (err) {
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
  const bankBlock = !bankAllowed ? t("payroll.exports.bank.approvedOnly") : purposeBlock;

  return (
    <Sheet
      open
      size="lg"
      title={t("payroll.exports.title")}
      subtitle={t("payroll.exports.subtitle")}
      consequence={t("payroll.exports.consequence")}
      pending={pending}
      notice={error ? <CommandError error={error} /> : undefined}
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
            { id: "glJournal", label: t("payroll.exports.tab.glJournal") },
            { id: "registerCsv", label: t("payroll.exports.tab.registerCsv") },
          ]}
        >
          {(id) => {
            if (id === "wageLedger") {
              return (
                <RegisterSheetStack>
                  <div className="row">
                    {guardedButton(t("payroll.exports.loadPreview"), "secondary", purposeBlock, () => void runPreview("wageLedger"))}
                    {guardedButton(t("payroll.exports.downloadCsv"), "primary", purposeBlock, () => void runDownload("ledgerCsv"))}
                    {guardedButton(t("payroll.exports.downloadXlsx"), "secondary", purposeBlock, () => void runDownload("ledgerXlsx"))}
                    {ledger && (
                      <Button size="sm" variant="secondary" onClick={() => window.print()}>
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
                  {!bankAllowed && <Banner tone="warn">{t("payroll.exports.bank.approvedOnly")}</Banner>}
                  <div className="row">
                    {guardedButton(t("payroll.exports.loadPreview"), "secondary", bankBlock, () => void runPreview("bankTransfer"))}
                    {guardedButton(t("payroll.exports.downloadCsv"), "primary", bankBlock, () => void runDownload("bankCsv"))}
                  </div>
                  {bankBatch && <BankTransferPreview batch={bankBatch} />}
                </RegisterSheetStack>
              );
            }
            if (id === "glJournal") {
              return (
                <RegisterSheetStack>
                  <div className="row">
                    {guardedButton(t("payroll.exports.loadPreview"), "secondary", purposeBlock, () => void runPreview("glJournal"))}
                    {guardedButton(t("payroll.exports.downloadCsv"), "primary", purposeBlock, () => void runDownload("glCsv"))}
                  </div>
                  {glReport && <GlJournalPreview report={glReport} />}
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
                  <Button size="sm" variant="primary" onClick={downloadRegisterCsv}>
                    {t("payroll.run.exportDownload")}
                  </Button>
                </div>
              </RegisterSheetStack>
            );
          }}
        </Tabs>
      </RegisterSheetStack>
    </Sheet>
  );
}
