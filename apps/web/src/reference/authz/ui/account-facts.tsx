// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import { useManagedLogins } from "./use-managed-logins";

const FACTS = ["before_sign_in", "grants_ended", "no_grant"] as const;
type AccountFacts = Record<(typeof FACTS)[number], { id: string; name: string }[]> & { employees_without_role: number };

/**
 * Accounts by what they lack, each with its number and its people behind it. Most employees never hold a role, so they
 * are a number, which opens the accounts list on them for whoever manages access in the whole company.
 */
export function AccountFactLists({ facts }: { facts: AccountFacts }) {
  const opensList = useManagedLogins() === "all";
  const roleless = t("access.facts.employees_without_role", { count: facts.employees_without_role });
  const lists = FACTS.filter((fact) => facts[fact].length > 0).map((fact) => {
    const title = t(`access.facts.${fact}`, { count: facts[fact].length });
    return (
      <details key={fact}>
        <summary><Chip tone="warn">{title}</Chip></summary>
        <Table label={title} rows={facts[fact]} rowId={(a) => a.id}
          columns={[{ header: t("access.col.person"), cell: (a) => fact === "before_sign_in"
            ? <Link to="/people" search={{ view: "accounts", sel: a.id }} className={buttonClass("ghost")}>{a.name}</Link>
            : <Link to="/access/people/$accountId" params={{ accountId: a.id }} search={{ grant: true }} className={buttonClass("ghost")}>{a.name}</Link> }]} />
      </details>
    );
  });
  return <>
    {lists}
    {facts.employees_without_role > 0 && (opensList ? <Link to="/people" search={{ view: "accounts", norole: true }}>{roleless}</Link> : roleless)}
  </>;
}
