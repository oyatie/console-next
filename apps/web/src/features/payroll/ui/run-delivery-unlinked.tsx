// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";

type PayrollUnlinkedPayslipRecipient = components["schemas"]["PayrollUnlinkedPayslipRecipient"];
type People = readonly PayrollUnlinkedPayslipRecipient[];

/** Each name opens the person's card, where whoever may invite them to an account does. */
function WithoutPayslip({ people, title }: { people: People; title: string }) {
  if (people.length === 0) return null;
  return (
    <Card title={title} meta={<Chip tone="warn">{t("payrollRun.delivery.unlinkedTag")}</Chip>}>
      <Table
        label={title}
        rows={[...people]}
        rowId={(person) => person.line_id}
        density="compact"
        mobileLayout="compact"
        columns={[{ header: t("payroll.run.col.name"), card: "title", cell: (person) => person.employee_id
          ? <Link to="/people/$id" params={{ id: person.employee_id }}>{person.employee_display_name}</Link> : person.employee_display_name }]}
      />
    </Card>
  );
}

/** People the run could not deliver a payslip to, because no account is linked to them yet. */
export const UnlinkedRecipients = ({ people }: { people: People }) => (
  <WithoutPayslip people={people} title={t("payrollRun.delivery.unlinkedTitle", { count: people.length })} />
);

/** People whose payslip is held because the bank file attested paid did not pay them. */
export const UnpaidHeld = ({ people }: { people: People }) => (
  <WithoutPayslip people={people} title={t("payrollRun.delivery.heldTitle", { count: people.length })} />
);
