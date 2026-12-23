// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import type { PayrollRunDetail } from "../domain/run-register";
import { unpaidByBankFile } from "../present";

/** The people the bank transfer file leaves unpaid, with their net and why: never counted as paid. */
export function UnpaidByBankFile({ summary }: { summary: PayrollRunDetail["bank_transfer"] }) {
  const unpaid = unpaidByBankFile(summary);
  if (!unpaid) return null;
  return (
    <Card title={unpaid.title} meta={<Chip tone="warn">{t("payrollRun.unpaid.tag")}</Chip>}>
      <Table
        label={unpaid.title}
        rows={unpaid.rows}
        rowId={(row) => row.key}
        density="compact"
        mobileLayout="compact"
        columns={[
          { header: t("payroll.run.col.name"), card: "title", cell: (row) => row.name },
          { header: t("payroll.exports.bank.exclusionReason"), card: "status", cell: (row) => row.reason },
          { header: t("payroll.run.col.netPay"), card: "fact", cell: (row) => row.net },
        ]}
      />
    </Card>
  );
}
