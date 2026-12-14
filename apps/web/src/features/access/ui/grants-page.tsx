// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Users } from "lucide-react";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { PersonLabel, PersonRecordLink } from "../../../reference/person/ui/person-label";
import { Banner } from "../../../ui/banner/banner";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { SearchField } from "../../../ui/search/search-field";
import { SelectField } from "../../../ui/select/select-field";
import { grantsQuery, type AccessGrant, type Account } from "../api";
import { ENDING_DAYS, filterGrants } from "../domain/grant-filter";
import { accountLabel, grantPerson, periodText, scopeText } from "../present";
import { AccessNavTabs } from "./access-head";
import { AccessRequests } from "./access-requests";
import { AccountPick } from "./account-pick";
import { GrantChange, type ChangeMode } from "./grant-change";
import { GrantSheet } from "./grant-sheet";
import { GrantState } from "./grant-state";
import { GrantUndo } from "./grant-undo";
import { useAccessContext } from "./use-access-context";
import { useOrgRoots } from "./use-org-roots";
import s from "./access.module.css";

export { GrantState };

/**
 * Grants list: every live grant with search over name, employee number, and role, a role filter and
 * "ending within 30 days"; holder details, scope headcount, period, passkey state, and row actions.
 */
export function GrantsPage({ role }: { role?: string }) {
  const ctx = useAccessContext();
  const roots = useOrgRoots();
  const [roleFilter, setRoleFilter] = useState<string | null>(null);
  const selectedRole = role ?? roleFilter;
  const grants = useQuery({ ...grantsQuery(selectedRole ? { role_id: selectedRole } : undefined), placeholderData: keepPreviousData });
  const [picking, setPicking] = useState(false);
  const grantAction = useRef<HTMLButtonElement>(null);
  const returnToAction = useRef(false);
  const [granting, setGranting] = useState<Account | null>(null);
  useEffect(() => {
    if (!granting && returnToAction.current) {
      grantAction.current?.focus();
      returnToAction.current = false;
    }
  }, [granting]);
  const [changing, setChanging] = useState<{ g: AccessGrant; mode: ChangeMode } | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [saved, setSaved] = useState<{ message: string; grants: AccessGrant[]; operationId: string } | null>(null);
  const [q, setQ] = useState("");
  const [ending, setEnding] = useState(false);
  const today = todayKst();
  const fresh = new Set(saved?.grants.map((g) => g.id));
  const items = grants.data?.items ?? [];
  const rows = filterGrants(items, { q, role: roleFilter, ending }, today);
  const roleOptions = [{ id: "", label: t("accessGrants.role.all") }, ...ctx.roles.map((r) => ({ id: r.id, label: r.name_ko }))];
  const resetFilters = () => { setQ(""); setEnding(false); setRoleFilter(null); };
  const pageRead = readGroup([ctx.q, grants]);
  const ready = Boolean(grants.data && !pageRead.error && !pageRead.isPending);
  const title = !ready || grants.isPlaceholderData
    ? t("access.nav.grants")
    : selectedRole
      ? t("accessGrants.holders", {
          role: ctx.roles.find(r => r.id === selectedRole)?.name_ko ?? items[0]?.role_name_ko ?? t("accessGrants.role"),
          count: new Set(items.map(g => g.account_id)).size,
        })
      : t("access.grants.count", { count: items.length });

  return (
    <ListRecord
      q={pageRead}
      tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
      head={{
        title,
        primary: ready ? (
          <Button ref={grantAction} variant="primary" onClick={() => setPicking(true)}>
            {t("access.grant.title")}
          </Button>
        ) : undefined,
        actions: ready ? (
          <>
            {selectedRole && (role
              ? <Link to="/access/grants" className={buttonClass("ghost")} onClick={resetFilters}>{t("accessGrants.reset")}</Link>
              : <Button variant="ghost" onClick={resetFilters}>{t("accessGrants.reset")}</Button>)}
            <Link to="/access/grants/bulk" className={buttonClass()}>
              <Users size={16} aria-hidden />
              {t("access.bulk.open")}
            </Link>
          </>
        ) : undefined,
      }}
      find={ready && items.length > 0 ? <SearchField label={t("accessGrants.find")} value={q} onChange={setQ} className={s.findField} /> : undefined}
      filters={
        ready && items.length > 0 ? (
          <>
            {!role && (
              <SelectField
                label={t("accessGrants.role")}
                hideLabel
                required={false}
                options={roleOptions}
                value={roleFilter ?? ""}
                onChange={(id) => setRoleFilter(id || null)}
                placeholder={t("accessGrants.role.all")}
              />
            )}
            <ToggleButton look="chip" size="sm" pressed={ending} onClick={() => setEnding(!ending)}>
              {t("accessGrants.ending", { days: ENDING_DAYS })}
            </ToggleButton>
          </>
        ) : undefined
      }
      notes={
        (done || saved) ? (
          <>
            {done && <Banner live="polite">{done}</Banner>}
            {saved && <GrantUndo message={saved.message} grants={saved.grants} operationId={saved.operationId} onDone={(m) => (setSaved(null), setDone(m))} onDismiss={() => setSaved(null)} />}
          </>
        ) : undefined
      }
      list={
        grants.data ? (
          <div className={s.grants}>
            {!items.length ? (
              <EmptyState title={t(selectedRole ? "accessGrants.none.filtered" : "access.grants.none")} reason={t(selectedRole ? "accessGrants.none.filtered.reason" : "access.grants.none.reason")} />
            ) : !rows.length ? (
              <EmptyState title={t("accessGrants.none.filtered")} reason={t("accessGrants.none.filtered.reason")} />
            ) : (
              <LongTable
                label={t("accessGrants.shown", { shown: rows.length, total: items.length })}
                rows={rows}
                rowId={(g) => g.id}
                hasMore={false}
                onLoadMore={() => {}}
                mobileLayout="compact"
                empty={null}
                findSlot={null}
                columns={[
                  { id: "person", card: "title", rowHeader: true, width: "2fr", header: t("access.col.person"), cell: (g) => <bdi className={s.personCell}><Link className={`${s.grantText} ${s.plainLink}`} to="/access/people/$accountId" params={{ accountId: g.account_id }}><PersonLabel person={grantPerson(g, ctx.accounts)} peers={ctx.accounts} linked={false} /></Link> <PersonRecordLink person={grantPerson(g, ctx.accounts)} peers={ctx.accounts} /></bdi> },
                  { id: "role", card: "fact", width: "2fr", header: t("access.col.role"), cell: (g) => <bdi className={s.grantText} title={g.role_name_ko}>{g.role_name_ko}</bdi> },
                  { id: "scope", card: "fact", header: t("access.col.scope"), cell: (g) => <bdi className={s.grantText} title={scopeText(roots, g.scope)}>{scopeText(roots, g.scope)}</bdi> },
                  { id: "until", card: "fact", width: 240, header: t("access.col.until"), cell: (g) => <bdi className={`num ${s.nowrap}`}>{periodText(g)}</bdi> },
                  { id: "passkey", card: "omit", width: 96, header: t("access.col.passkey"), cell: (g) => t(g.account_has_passkey ? "accessGrants.passkey.yes" : "accessGrants.passkey.no") },
                  { id: "state", card: "status", header: t("access.col.state"), cell: (g) => <GrantState g={g} fresh={fresh.has(g.id)} /> },
                  {
                    id: "actions", card: "action", width: 168,
                    header: <span className="sr-only">{t("access.roles.col.actions")}</span>,
                    cell: (g) => (
                      <div className={s.actions}>
                        <Button size="sm" variant="ghost" aria-label={t("access.change.end.label", { name: accountLabel(grantPerson(g, ctx.accounts), g.account_id, ctx.accounts), role: g.role_name_ko })} onClick={() => setChanging({ g, mode: "end" })}>{t("access.change.mode.end")}</Button>
                        <Button size="sm" variant="ghost-danger" aria-label={t("access.change.revoke.label", { name: accountLabel(grantPerson(g, ctx.accounts), g.account_id, ctx.accounts), role: g.role_name_ko })} onClick={() => setChanging({ g, mode: "revoke" })}>{t("access.change.mode.revoke")}</Button>
                      </div>
                    ),
                  },
                ]}
              />
            )}
            {Boolean(pageRead.data && !pageRead.error) && <AccessRequests accounts={ctx.accounts} onGrant={setGranting} />}
          </div>
        ) : null
      }
      overlays={
        <>
          {picking && (
            <Dialog open title={t("access.grants.new")} onClose={() => setPicking(false)}>
              <QueryState q={ctx.q} layout="list">{() => <AccountPick
                accounts={ctx.accounts} ops={ctx.opsIds} loading={ctx.accountsQ.isFetching}
                onPick={account => { returnToAction.current = true; setPicking(false); setGranting(account); }}
              />}</QueryState>
              <Button variant="ghost" onClick={() => setPicking(false)}>{t("common.cancel")}</Button>
            </Dialog>
          )}
          {ctx.cat.data && ctx.rolesLoaded && granting && (
            <GrantSheet
              account={granting}
              me={ctx.me}
              ops={ctx.ops}
              opsIds={ctx.opsIds}
              cat={ctx.cat.data}
              roles={ctx.roles}
              setup={ctx.setup}
              onClose={() => setGranting(null)}
              onGranted={(m, made, operationId) => (setGranting(null), setDone(null), setSaved({ message: m, grants: made, operationId }))}
            />
          )}
          <GrantChange key={changing ? `${changing.g.id}:${changing.mode}` : "none"} grant={changing?.g ?? null} mode={changing?.mode} onClose={() => setChanging(null)} onDone={(m) => (setChanging(null), setDone(m))} />
        </>
      }
    />
  );
}
