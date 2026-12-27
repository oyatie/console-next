// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { ACCOUNT_STATUS, labeled } from "../../../lib/labels";
import { closedLogin } from "../../../reference/person/present";
import { PersonLabel, PersonRef } from "../../../reference/person/ui/person-label";
import { Chip } from "../../../ui/chip";
import type { LongColumn } from "../../../ui/long-table/long-table";
import { Muted } from "../../../ui/muted/muted";

type Person = components["schemas"]["DirectoryPerson"];

/** Built per render: headers read the catalog, which loads after this module; `open` is the account in the panel. */
export const accountColumns = (peers: readonly Person[], open?: string): LongColumn<Person>[] => [
  // The open account's row is marked, so the panel beside the list says whose it is.
  {
    id: "name",
    header: t("accounts.col.name"),
    // The ops account is the one preset: named as such, never by a role title.
    cell: (p) => <>{p.id === open ? <strong aria-current="true"><PersonLabel line person={p} peers={peers} linked={false} /></strong> : <PersonLabel line person={p} peers={peers} linked={false} />}{p.is_tenant_ops && <> <Chip tone="info">{t("accounts.ops")}</Chip></>}</>,
    rowHeader: true,
    width: "40%",
  },
  {
    id: "employee",
    header: t("accounts.col.employee"),
    cell: (p) => (p.employee_id ? <PersonRef account={p} details={false} /> : <Muted>{t("accounts.unlinked")}</Muted>),
    width: "2fr",
  },
  {
    id: "status",
    header: t("accounts.col.status"),
    cell: (p) => {
      const st = labeled(ACCOUNT_STATUS, p.account_status);
      return <>{<Chip tone={st.tone}>{st.label}</Chip>} {!p.is_active && <Chip>{closedLogin(p)}</Chip>}</>;
    },
  },
  { id: "passkey", header: t("accounts.col.passkey"), cell: (p) => t(p.has_passkey ? "accounts.passkey.yes" : "accounts.passkey.no"), width: 96 },
  { id: "created", header: t("accounts.col.created"), cell: (p) => <span className="num">{fmtDateTime(p.created_at)}</span>, width: 128 },
];
