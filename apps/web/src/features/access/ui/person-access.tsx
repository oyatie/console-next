// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { codeText } from "../../../lib/labels";
import { OutcomeLink } from "../../../lib/react/outcome-link";
import { readGroup } from "../../../lib/react/query-view";
import { orgStructureRef } from "../../../reference/entity/api";
import { personLabel, personName } from "../../../reference/person/present";
import { PersonRef } from "../../../reference/person/ui/person-label";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { RecordPattern } from "../../../ui/patterns/record";
import { effectiveQuery, grantsQuery, type AccessEffectiveEntry, type AccessGrant } from "../api";
import { LEVELS } from "../domain/grid";
import type { OrgNode } from "../domain/scope";
import { domainText, levelText, periodText, scopeText, untilText } from "../present";
import { AccessNavTabs } from "./access-head";
import { FormerJob } from "./former-job";
import { GrantChange, type ChangeMode } from "./grant-change";
import { GrantSheet } from "./grant-sheet";
import { EnforcementChip, PersonHead } from "./holder";
import { OpsUsageCard } from "./ops-usage";
import { useAccessContext } from "./use-access-context";
import { useReasons } from "./use-reasons";
import s from "./access.module.css";

/**
 * Effective capabilities for one account: every domain reached, at which levels, over what scope,
 * and the grant behind it, followed by domains not reached.
 */
function CanDo({ entries, order, grants, roots }: { entries: AccessEffectiveEntry[]; order: string[]; grants: readonly AccessGrant[]; roots: readonly OrgNode[] }) {
  const ctx = useAccessContext();
  const reasons = useReasons();
  const states = new Set(entries.map((e) => e.enforcement));
  const seen = new Set<string>();
  const source = (r: AccessEffectiveEntry) => {
    if (seen.has(r.grant_id)) return t("access.person.source.same", { role: r.role_name_ko });
    seen.add(r.grant_id);
    const g = grants.find((x) => x.id === r.grant_id);
    const by = personName(ctx.accounts.find((a) => a.id === g?.granted_by)?.display_name);
    const reason = reasons.codes.find((c) => c.code === g?.reason_code)?.label ?? (g?.reason_code ? codeText(`accessCodes.reason.${g.reason_code}`, g.reason_code) : "");
    return t("access.person.source", { role: r.role_name_ko, by, on: g ? fmtDateTime(g.granted_at) : "", until: untilText(r.valid_to), reason });
  };
  const reached = order.filter((d) => entries.some((e) => e.domain === d));
  const rest = (ctx.cat.data?.domains ?? []).filter((d) => d.grantable && !reached.includes(d.domain)).map((d) => domainText(d.domain));
  return (
    <div className={s.acc}>
      {reached.map((d) => {
        const rows = entries.filter((e) => e.domain === d);
        return (
          <Fragment key={d}>
            <strong>{domainText(d)}</strong>
            <div className={s.stack}>
              {[...new Set(rows.map((r) => r.grant_id))].map((id) => {
                const mine = rows.filter((r) => r.grant_id === id);
                const r = mine[0]!;
                return (
                  <div key={id}>
                    <div className={s.chips}>
                      {LEVELS.filter((l) => mine.some((x) => x.level === l)).map((l) => <Chip key={l} tone="info">{levelText(l)}</Chip>)}
                      <span>{scopeText(roots, r.scope)}</span>
                      {states.size > 1 && <EnforcementChip e={r.enforcement} />}
                    </div>
                    <div className={s.src}>{source(r)}</div>
                    {r.caveats.length > 0 && <span className={s.src}>{r.caveats.map((c) => codeText(`accessCodes.caveat.${c}`, c)).join(" · ")}</span>}
                  </div>
                );
              })}
            </div>
          </Fragment>
        );
      })}
      {rest.length > 0 && <><span className="muted">{t("access.person.rest")}</span><span className="muted">{t("access.person.rest.text", { domains: rest.join(", ") })}</span></>}
    </div>
  );
}

/** Effective access by person: what one account may do and the grants behind it, with grant, period change, and revoke in place. */
export function PersonAccess({ accountId, grant: granting = false, onGrant }: {
  accountId: string;
  /** The grant sheet is open exactly while the link says so, so back, forward and a shared link agree with the screen. */
  grant?: boolean;
  onGrant: (open: boolean) => void;
}) {
  const ctx = useAccessContext();
  const tree = useQuery(orgStructureRef);
  const eff = useQuery(effectiveQuery(accountId));
  const grants = useQuery(grantsQuery({ account_id: accountId }));
  const [changing, setChanging] = useState<{ g: AccessGrant; mode: ChangeMode } | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [operationId, setOperationId] = useState<string>();
  const account = ctx.accounts.find((a) => a.id === accountId);
  const name = account ? personLabel(account).name : undefined;
  const order = ctx.cat.data?.domains.map((d) => d.domain) ?? [];
  const roots = (tree.data?.entities ?? []) as OrgNode[];
  const held = grants.data?.items ?? [];
  const e = eff.data;
  const one = e && new Set(e.entries.map((entry) => entry.enforcement)).size === 1 ? e.entries[0]?.enforcement : undefined;
  // The page waits for who I am too: a grant sheet needs the phase, and a failed read shows. Not for ops: without it the
  // page only hides what is ops-only.
  const pageRead = readGroup([eff, grants, ctx.meQ]);

  return (
    <RecordPattern
      q={pageRead}
      tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
      back={{ to: "/access/grants", label: t("access.nav.grants") }}
      head={{
        title: t("access.person.title"),
        recordTitle: name ?? t("access.person.title"),
        crumbs: <Crumbs items={[<Link key="grants" to="/access/grants">{t("access.nav.grants")}</Link>]} current={name ?? t("access.person.title")} />,
        primary: account && e && !e.is_ops ? {
          id: "grant-person",
          label: t("access.grant.title"),
          icon: <Plus size={16} aria-hidden />,
          onAction: () => onGrant(true),
        } : undefined,
      }}
      strip={
        account ? (
          <div className={s.titleRow}>
            <PersonHead
              a={account}
              ops={Boolean(account.is_tenant_ops) || Boolean(ctx.opsIds?.has(account.id))}
              details={!account.employee_id}
              title={<strong className={s.personTitle}>{name}</strong>}
            />
            <PersonRef account={account} wrap />
          </div>
        ) : undefined
      }
      notes={<>
        {done && <Banner live="polite" actions={operationId && <OutcomeLink id={operationId} />}>{done}</Banner>}
        {e?.former_job && <FormerJob accountId={accountId} job={e.former_job} onKept={(m) => (setDone(m), setOperationId(undefined))} />}
      </>}
      sections={
        e ? (
          <Card
            title={name ? t("access.person.can", { name }) : t("access.person.title")}
            meta={one === "PREPARED" ? <Chip tone="info">{t("access.person.fromGoLive")}</Chip> : one && one !== "ENFORCED" && <EnforcementChip e={one} />}
            flush
          >
            {e.is_ops ? <Banner placement="page">{t("access.person.ops")}</Banner>
              : e.entries.length ? <CanDo entries={e.entries} order={order} grants={held} roots={roots} />
              : <EmptyState title={t("access.person.none", { name: name ?? t("people.label.unnamed") })} reason={t(e.phase === "SETUP" ? "access.person.none.setup" : "access.person.none.reason")} />}
          </Card>
        ) : null
      }
      spine={
        e ? (
          e.is_ops ? (
            <OpsUsageCard />
          ) : (
            <Card title={t("access.grants.count", { count: held.length })} flush>
              {held.length ? (
                <ul className={s.held}>
                  {held.map((g) => (
                    <li key={g.id}>
                      <div className={s.stack}>
                        <strong>{g.role_name_ko}</strong>
                        <div className={s.src}>{scopeText(roots, g.scope)} · {periodText(g)}</div>
                      </div>
                      <div className={s.actions}>
                        <Button variant="ghost" aria-label={t("access.change.end.label", { name: personName(g.account_display_name), role: g.role_name_ko })} onClick={() => setChanging({ g, mode: "end" })}>{t("access.change.mode.end")}</Button>
                        <Button variant="ghost-danger" aria-label={t("access.change.revoke.label", { name: personName(g.account_display_name), role: g.role_name_ko })} onClick={() => setChanging({ g, mode: "revoke" })}>{t("access.change.mode.revoke")}</Button>
                      </div>
                    </li>
                  ))}
                </ul>
              ) : (
                <EmptyState title={t("access.grants.none")} reason={t("access.person.grants.none")} />
              )}
            </Card>
          )
        ) : undefined
      }
      overlays={
        <>
          {/* Who I am carries the phase that decides whether a reason is asked: the sheet waits for it. */}
          {granting && account && e && !e.is_ops && ctx.cat.data && ctx.rolesLoaded && ctx.me && (
            <GrantSheet account={account} me={ctx.me} ops={ctx.ops} opsIds={ctx.opsIds} cat={ctx.cat.data} roles={ctx.roles} setup={ctx.setup} onClose={() => onGrant(false)} onGranted={(m, _made, id) => (onGrant(false), setDone(m), setOperationId(id))} />
          )}
          <GrantChange key={changing ? `${changing.g.id}:${changing.mode}` : "none"} grant={changing?.g ?? null} mode={changing?.mode} onClose={() => setChanging(null)} onDone={(m) => (setChanging(null), setDone(m), setOperationId(undefined))} />
        </>
      }
    />
  );
}
