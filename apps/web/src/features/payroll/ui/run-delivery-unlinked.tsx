// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCan } from "../../../reference/authz/ui/use-can";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";

type PayrollUnlinkedPayslipRecipient = components["schemas"]["PayrollUnlinkedPayslipRecipient"];
type People = readonly PayrollUnlinkedPayslipRecipient[];

function WithoutPayslip({ people, title, action }: { people: People; title: string; action?: (person: PayrollUnlinkedPayslipRecipient) => ReactNode }) {
  if (people.length === 0) return null;
  return (
    <Card title={title} meta={<Chip tone="warn">{t("payrollRun.delivery.unlinkedTag")}</Chip>}>
      <Table
        label={title}
        rows={[...people]}
        rowId={(person) => person.line_id}
        density="compact"
        mobileLayout="compact"
        columns={[
          { header: t("payroll.run.col.name"), card: "title", cell: (person) => person.employee_display_name },
          ...(action ? [{ header: t("people.account.invite"), fit: true, cell: action }] : []),
        ]}
      />
    </Card>
  );
}

/** People the run could not deliver a payslip to, because no account is linked to them yet: each is invited from here. */
export function UnlinkedRecipients({ people }: { people: People }) {
  const invites = useCan()("user_manage");
  return <WithoutPayslip people={people} title={t("payrollRun.delivery.unlinkedTitle", { count: people.length })}
    action={invites ? (person) => person.employee_id && <Link to="/people" search={{ view: "accounts", act: "invite", employee: person.employee_id }}
      aria-label={`${t("people.account.invite")} · ${person.employee_display_name}`} className={buttonClass("ghost", { size: "sm" })}>{t("people.account.invite")}</Link> : undefined} />;
}

/** People whose payslip is held because the bank file attested paid did not pay them. */
export const UnpaidHeld = ({ people }: { people: People }) => (
  <WithoutPayslip people={people} title={t("payrollRun.delivery.heldTitle", { count: people.length })} />
);
