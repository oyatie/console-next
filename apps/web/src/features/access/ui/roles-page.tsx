// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus, Trash2 } from "lucide-react";
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { PhaseLine } from "../../../ui/page-head/phase-line";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Table } from "../../../ui/table";
import { grantsQuery, meQuery, rolesQuery, type AccessGrant, type AccessRole } from "../api";
import { linesText } from "../present";
import { AccessNavTabs } from "./access-head";
import { RoleDelete } from "./role-delete";
import s from "./access.module.css";

/** No preset roles: the empty state explains the workflow and opens role creation or bulk grants. */
function NoRoles() {
  return (
    <div className={s.stack}>
      <EmptyState
        title={t("access.roles.empty.title")}
        reason={t("access.roles.empty.reason")}
        actions={
          <>
            <Link to="/access/roles/new" className={buttonClass("primary")}>{t("access.roles.create")}</Link>
            <Link to="/access/grants/bulk" className={buttonClass()}>{t("access.bulk.open")}</Link>
          </>
        }
      />
      <div className={s.pad}>
        <ol className={s.steps}>
          <li><b>{t("access.roles.empty.step1.title")}</b>{t("access.roles.empty.step1.body")}</li>
          <li><b>{t("access.roles.empty.step2.title")}</b>{t("access.roles.empty.step2.body")}</li>
          <li><b>{t("access.roles.empty.step3.title")}</b>{t("access.roles.empty.step3.body")}</li>
        </ol>
      </div>
    </div>
  );
}

/** Holders: the count (opens their grants), marked when every one of their grants waits for go-live. */
function Holders({ r, grants }: { r: AccessRole; grants: readonly AccessGrant[] }) {
  if (!r.holder_count) return <span className="muted">{t("access.people", { count: 0 })}</span>;
  const mine = grants.filter((g) => g.role_id === r.id);
  return (
    <div className={s.actions}>
      <Link className={s.plainLink} to="/access/grants" search={{ role: r.id }}>{t("access.people", { count: r.holder_count })}</Link>
      {mine.length > 0 && mine.every((g) => g.enforcement === "PREPARED") && <Chip tone="info">{t("access.roles.fromGoLive")}</Chip>}
    </div>
  );
}

/** Role list: every tenant role with what it allows, who holds it, and copy, edit, or delete actions. */
export function RolesPage() {
  const me = useQuery(meQuery);
  const roles = useQuery(rolesQuery);
  const grants = useQuery(grantsQuery());
  const [deleting, setDeleting] = useState<AccessRole | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const live = grants.data?.items ?? [];
  const items = roles.data?.items ?? [];
  const phase = !me.error ? me.data?.phase : undefined;
  const ready = Boolean(roles.data && !roles.error && !roles.isPending);

  return (
    <ListRecord
      q={roles}
      tabs={<AccessNavTabs failed={Boolean(roles.error)} />}
      head={{
        title: ready && items.length ? t("access.roles.count", { count: items.length }) : t("access.nav.roles"),
        asOf: !roles.error && phase ? (
          <PhaseLine phase={phase === "SETUP" ? "setup" : "operating"}>
            {t(phase === "SETUP" ? "access.phase.setup" : "access.phase.operating")}
          </PhaseLine>
        ) : undefined,
        primary: ready && items.length > 0 ? (
          <Link to="/access/roles/new" className={buttonClass("primary")}>
            <Plus size={16} aria-hidden />
            {t("access.roles.create")}
          </Link>
        ) : undefined,
      }}
      notes={done && <Banner live="polite">{done}</Banner>}
      list={
        roles.data ? (
          items.length ? (
            <Table
              label={t("access.roles.count", { count: items.length })}
              rows={items}
              rowId={(r) => r.id}
              mobileLayout="compact"
              columns={[
                { card: "fact", rowHeader: true, header: t("access.roles.col.name"), cell: (r) => <Link className={s.plainLink} to="/access/roles/$roleId" params={{ roleId: r.id }}>{r.name_ko}</Link> },
                { card: "title", header: t("access.roles.col.lines"), cell: (r) => <><span className={`muted ${s.desktopOnly}`}>{linesText(r.lines)}</span><bdi className={s.phoneOnly}>{[linesText(r.lines), t("access.people", { count: r.holder_count })].join(" · ")}</bdi></> },
                { card: "omit", header: t("access.roles.col.holders"), cell: (r) => <Holders r={r} grants={live} /> },
                {
                  card: "action",
                  header: <span className="sr-only">{t("access.roles.col.actions")}</span>,
                  cell: (r) => (
                    <div className={s.actions}>
                      <Link to="/access/roles/new" search={{ copy: r.id }} className={buttonClass("ghost", { size: "sm" })} aria-label={t("access.roles.copy.label", { name: r.name_ko })}>{t("access.roles.copy")}</Link>
                      <Link to="/access/roles/$roleId" params={{ roleId: r.id }} className={buttonClass("ghost", { size: "sm" })} aria-label={t("access.roles.edit.label", { name: r.name_ko })}>{t("access.roles.edit")}</Link>
                      <Button size="sm" variant="ghost-danger" aria-label={t("access.roles.delete.label", { name: r.name_ko })} onClick={() => setDeleting(r)}><Trash2 size={16} aria-hidden /></Button>
                    </div>
                  ),
                },
              ]}
            />
          ) : (
            <NoRoles />
          )
        ) : null
      }
      overlays={
        <RoleDelete role={deleting} onClose={() => setDeleting(null)} onDeleted={(m) => (setDeleting(null), setDone(m))} />
      }
    />
  );
}
