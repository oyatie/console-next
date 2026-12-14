// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowRight, Check, Info, TriangleAlert } from "lucide-react";
import { t } from "@console/i18n";
import { ACCESS_ENFORCEMENT } from "../../../lib/labels";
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
import { grantsQuery, type AccessGrant, type Account } from "../api";
import { blocking, readiness, type Check as Item } from "../domain/readiness";
import type { OrgNode } from "../domain/scope";
import { grantPerson, periodText, storedScope } from "../present";
import { AccessNavTabs } from "./access-head";
import { useAccessContext } from "./use-access-context";
import { useOrgRoots } from "./use-org-roots";
import s from "./access.module.css";

const ICON = { ok: Check, bad: TriangleAlert, info: Info } as const;

function Row({ c, ops, accounts, setup }: { c: Item; ops: string; accounts: readonly Account[]; setup: boolean }) {
  const Icon = ICON[c.tone];
  const who = "account" in c ? c.account.name : ops;
  const person = "account" in c ? accounts.find((a) => a.id === c.account.id) ?? c.account : undefined;
  const titleKey = c.code === "single_ops_holder" ? ("accessGrants.ready.single_ops_holder" as const) : (`access.ready.${c.code}` as const);
  const textKey =
    c.code === "single_ops_holder"
      ? ("accessGrants.ready.single_ops_holder.text" as const)
      : c.code === "no_grant" && !setup
        ? ("access.ready.no_grant.text.operating" as const)
        : (`access.ready.${c.code}.text` as const);
  return (
    <div className={s.check}>
      <Icon size={18} className={s[c.tone]} aria-hidden />
      <div>
        <strong>{t(titleKey, { name: who })}</strong>
        {person && <div><PersonLabel person={person} peers={accounts} /></div>}
        <p>{t(textKey, { name: who })}{"alsoNoPasskey" in c && c.alsoNoPasskey && <> {t("access.ready.alsoNoPasskey")}</>}</p>
      </div>
      {"account" in c && c.code !== "no_passkey" && <Link to="/access/people/$accountId" params={{ accountId: c.account.id }} search={{ grant: true }} className={buttonClass()} aria-label={t("people.label.grant", { name: personLabel(person!, accounts).text })}>{t("access.grant.title")}</Link>}
      {c.code === "no_passkey" && <Link to="/people" search={{ view: "accounts" }} className={buttonClass()}>{t("access.ready.no_passkey.fix")}</Link>}
      {c.code === "only_ops_manages" && <Link to="/access/roles/new" className={buttonClass("ghost")}>{t("access.roles.create")}</Link>}
      {c.code === "no_accounts" && <Link to="/people" search={{ view: "accounts" }} className={buttonClass("ghost")}>{t("access.ready.no_accounts.fix")}</Link>}
      {c.code === "single_ops_holder" && <Link to="/account" className={buttonClass("ghost")}>{t("accessGrants.ready.single_ops_holder.fix")}</Link>}
    </div>
  );
}

function ReadinessBody({
  grants,
  accounts,
  opsIds,
  ops,
  opsHoldersCount,
  opsName,
  manages,
  roots,
  setup,
}: {
  grants: readonly AccessGrant[];
  accounts: readonly Account[];
  opsIds: ReadonlySet<string> | undefined;
  ops: string | undefined;
  opsHoldersCount: number | undefined;
  opsName: string;
  manages: ReadonlySet<string>;
  roots: readonly OrgNode[];
  setup: boolean;
}) {
  const checks = readiness(
    accounts.map((a) => ({ ...a, name: personLabel(a).name, active: a.is_active })),
    grants.map((x) => ({ account_id: x.account_id, enforcement: x.enforcement, manages_access: manages.has(x.role_id) })),
    opsIds ?? ops,
    opsHoldersCount,
  );
  const prepared = grants.filter((x) => x.enforcement === "PREPARED");
  const enforced = grants.filter((x) => x.enforcement === "ENFORCED");
  const title = setup
    ? `${t("accessGrants.ready.now", { count: enforced.length })} · ${t("accessGrants.ready.golive", { count: prepared.length })}`
    : t("access.ready.all", { count: grants.length });

  return (
    <div className={s.stack}>
      <Card label={t("access.ready.checks", { count: blocking(checks) })} flush>
        {checks.map((c, i) => <Row key={`${c.code}:${"account" in c ? c.account.id : i}`} c={c} ops={opsName} accounts={accounts} setup={setup} />)}
      </Card>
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

/** Go-live readiness: the grants go-live switches on and checks for staff who would sign in without access or passkeys. */
export function ReadinessPage() {
  const ctx = useAccessContext();
  const roots = useOrgRoots();
  const grants = useQuery(grantsQuery());
  const manages = new Set(ctx.roles.filter((r) => r.lines.some((l) => l.domain === "access" && l.levels.includes("edit"))).map((r) => r.id));
  const opsName = personName(ctx.accounts.find((a) => a.id === ctx.ops)?.display_name);
  const pageRead = readGroup([ctx.q, grants]);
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
            grants={grants.data.items}
            accounts={ctx.accounts}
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
