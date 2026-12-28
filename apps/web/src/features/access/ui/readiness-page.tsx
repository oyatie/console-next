// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowRight, Check, Info } from "lucide-react";
import { t } from "@console/i18n";
import { ACCESS_ENFORCEMENT } from "../../../lib/labels";
import { AccountFactLists } from "../../../reference/authz/ui/account-facts";
import { readGroup } from "../../../lib/react/query-view";
import { personLabel, personName } from "../../../reference/person/present";
import { PersonLabel, PersonRecordLink } from "../../../reference/person/ui/person-label";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { EmptyState } from "../../../ui/empty-state";
import { EnumValue } from "../../../ui/enum-value";
import { PhaseLine } from "../../../ui/page-head/phase-line";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Table } from "../../../ui/table";
import { everyAccountQuery, everyGrantQuery, type AccessGrant, type Account } from "../api";
import { accountFacts, readiness, type Note } from "../domain/readiness";
import type { OrgNode } from "../domain/scope";
import { grantPerson, periodText, storedScope } from "../present";
import { AccessNavTabs } from "./access-head";
import { useAccessContext } from "./use-access-context";
import { useOrgRoots } from "./use-org-roots";
import s from "./access.module.css";

const ICON = { ops_full: Check, no_accounts: Info, only_ops_manages: Info, single_ops_holder: Info } as const;

function Row({ code, ops }: { code: Note; ops: string }) {
  const Icon = ICON[code];
  const [title, text] = code === "single_ops_holder"
    ? (["accessGrants.ready.single_ops_holder", "accessGrants.ready.single_ops_holder.text"] as const)
    : ([`access.ready.${code}`, `access.ready.${code}.text`] as const);
  return (
    <div className={s.check}>
      <Icon size={18} className={s[code === "ops_full" ? "ok" : "info"]} aria-hidden />
      <div>
        <strong>{t(title, { name: ops })}</strong>
        <p>{t(text, { name: ops })}</p>
      </div>
      {code === "only_ops_manages" && <Link to="/access/roles/new" className={buttonClass("ghost")}>{t("access.roles.create")}</Link>}
      {code === "no_accounts" && <Link to="/people" search={{ view: "accounts" }} className={buttonClass("ghost")}>{t("access.ready.no_accounts.fix")}</Link>}
      {code === "single_ops_holder" && <Link to="/account" className={buttonClass("ghost")}>{t("accessGrants.ready.single_ops_holder.fix")}</Link>}
    </div>
  );
}

function ReadinessBody({
  ever,
  accounts,
  opsIds,
  ops,
  opsHoldersCount,
  opsName,
  manages,
  roots,
  setup,
}: {
  ever: readonly AccessGrant[];
  accounts: readonly Account[];
  opsIds: ReadonlySet<string> | undefined;
  ops: string | undefined;
  opsHoldersCount: number | undefined;
  opsName: string;
  manages: ReadonlySet<string>;
  roots: readonly OrgNode[];
  setup: boolean;
}) {
  const ready = accounts.map((a) => ({ ...a, name: personLabel(a, accounts).text, active: a.is_active }));
  const held = ever.map((x) => ({ account_id: x.account_id, enforcement: x.enforcement, manages_access: manages.has(x.role_id) }));
  // The rest of the page is about what holds now.
  const grants = ever.filter((x) => x.enforcement !== "ENDED" && x.enforcement !== "REVOKED");
  const prepared = grants.filter((x) => x.enforcement === "PREPARED");
  const enforced = grants.filter((x) => x.enforcement === "ENFORCED");
  const title = setup
    ? `${t("accessGrants.ready.now", { count: enforced.length })} · ${t("accessGrants.ready.golive", { count: prepared.length })}`
    : t("access.ready.all", { count: grants.length });

  return (
    <div className={s.stack}>
      <Card label={t("access.ready.checks")} flush>
        {readiness(ready, held, opsIds ?? ops, opsHoldersCount).map((code) => <Row key={code} code={code} ops={opsName} />)}
      </Card>
      <AccountFactLists facts={accountFacts(ready, held, opsIds ?? ops)} />
      <Card
        title={title}
        meta={grants.length > 0 && t("access.ready.spread", { people: new Set(grants.map((x) => x.account_id)).size, roles: new Set(grants.map((x) => x.role_id)).size })}
        flush
      >
        {grants.length ? (
          <Table
            label={t("access.ready.list")}
            rows={[...grants]}
            rowId={(x) => x.id}
            mobileLayout="compact"
            columns={[
              { card: "fact", rowHeader: true, header: t("access.col.person"), cell: (x) => <bdi className={s.personCell}><Link className={s.plainLink} to="/access/people/$accountId" params={{ accountId: x.account_id }}><PersonLabel person={grantPerson(x, accounts)} peers={accounts} linked={false} /></Link> <PersonRecordLink person={grantPerson(x, accounts)} peers={accounts} /></bdi> },
              { card: "title", header: t("access.col.role"), cell: (x) => <><bdi className={s.desktopOnly}>{x.role_name_ko}</bdi><bdi className={s.phoneOnly}>{[x.role_name_ko, storedScope(x.scope, roots), periodText(x)].join(" · ")}</bdi></> },
              { card: "omit", header: t("access.col.scope"), cell: (x) => storedScope(x.scope, roots) },
              { card: "omit", header: t("access.col.until"), fit: true, cell: (x) => <bdi className={`num ${s.nowrap}`}>{periodText(x)}</bdi> },
              { card: "status", header: t("access.col.state"), fit: true, cell: (x) => <EnumValue e={ACCESS_ENFORCEMENT} value={x.enforcement} /> },
            ]}
          />
        ) : (
          <EmptyState title={t("access.grants.none")} reason={t(setup ? "access.ready.none.reason" : "access.ready.none.reason.operating")} />
        )}
      </Card>
    </div>
  );
}

/** Go-live readiness: the grants go-live switches on, and the accounts by what they lack. */
export function ReadinessPage() {
  const ctx = useAccessContext();
  const roots = useOrgRoots();
  const grants = useQuery(everyGrantQuery);
  // Every number here is of all accounts; the shared read holds the first page of them.
  const more = (ctx.accountsQ.data?.total ?? 0) > ctx.accounts.length;
  const every = useQuery({ ...everyAccountQuery, enabled: more });
  const accounts = more ? every.data ?? [] : ctx.accounts;
  const manages = new Set(ctx.roles.filter((r) => r.lines.some((l) => l.domain === "access" && l.levels.includes("edit"))).map((r) => r.id));
  const opsName = personName(ctx.accounts.find((a) => a.id === ctx.ops)?.display_name);
  const pageRead = readGroup([ctx.q, grants, ...(more ? [every] : [])]);
  const ready = Boolean(grants.data && !pageRead.error && !pageRead.isPending);

  return (
    <ListRecord
      q={pageRead}
      tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
      head={{
        title: t("access.nav.ready"),
        asOf: ready ? (
          <PhaseLine phase={ctx.setup ? "setup" : "operating"}>
            {t(ctx.setup ? "access.ready.lede.setup" : "access.ready.lede.live")}
          </PhaseLine>
        ) : undefined,
        primary: ready && ctx.setup ? (
          <Link to="/setup/go-live" className={buttonClass("primary")}>
            <ArrowRight size={16} aria-hidden />
            {t("access.ready.goLive")}
          </Link>
        ) : undefined,
      }}
      list={
        grants.data ? (
          <ReadinessBody
            ever={grants.data}
            accounts={accounts}
            opsIds={ctx.opsIds}
            ops={ctx.ops}
            opsHoldersCount={ctx.opsHolders?.length}
            opsName={opsName}
            manages={manages}
            roots={roots}
            setup={ctx.setup}
          />
        ) : null
      }
    />
  );
}
