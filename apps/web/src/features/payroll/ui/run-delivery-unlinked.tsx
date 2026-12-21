// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";

type PayrollUnlinkedPayslipRecipient = components["schemas"]["PayrollUnlinkedPayslipRecipient"];

/** People the run could not deliver a payslip to, because no account is linked to them yet. */
export function UnlinkedRecipients({ people }: { people: readonly PayrollUnlinkedPayslipRecipient[] }) {
  if (people.length === 0) return null;
  const title = t("payrollRun.delivery.unlinkedTitle", { count: people.length });
  return (
    <Card title={title} meta={<Chip tone="warn">{t("payrollRun.delivery.unlinkedTag")}</Chip>}>
      <Table
        label={title}
        rows={[...people]}
        rowId={(person) => person.line_id}
        density="compact"
        mobileLayout="compact"
        columns={[{ header: t("payroll.run.col.name"), card: "title", cell: (person) => person.employee_display_name }]}
      />
    </Card>
  );
}

/** People whose payslip is held because the bank file attested paid did not pay them. */
export function UnpaidHeld({ people }: { people: readonly PayrollUnlinkedPayslipRecipient[] }) {
  if (people.length === 0) return null;
  const title = t("payrollRun.delivery.heldTitle", { count: people.length });
  return (
    <Card title={title} meta={<Chip tone="warn">{t("payrollRun.delivery.unlinkedTag")}</Chip>}>
      <Table
        label={title}
        rows={[...people]}
        rowId={(person) => person.line_id}
        density="compact"
        mobileLayout="compact"
        columns={[{ header: t("payroll.run.col.name"), card: "title", cell: (person) => person.employee_display_name }]}
      />
    </Card>
  );
}
