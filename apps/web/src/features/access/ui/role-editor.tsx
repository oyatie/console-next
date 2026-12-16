// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { readGroup, type ReadState } from "../../../lib/react/query-view";
import { modulesQuery } from "../../../reference/onboarding/api";
import { moduleReady, PAYROLL_MODULE } from "../../../reference/onboarding/domain/modules";
import { usePolicyRouted } from "../../../reference/settings/ui/use-policy-routed";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Field, TextInput } from "../../../ui/field/field";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { RecordPattern } from "../../../ui/patterns/record";
import { WizardPattern } from "../../../ui/patterns/wizard";
import { reasonProblem, type Reason } from "../../../ui/reason/reason";
import { ReasonField } from "../../../ui/reason/reason-field";
import { Tabs } from "../../../ui/tabs/tabs";
import { ACCESS_READS, accountsQuery, catalogQuery, createRole, grantsQuery, meQuery, opsQuery, roleQuery, roleVersionsQuery, rolesQuery, updateRole, type AccessCatalog, type AccessGrant, type AccessRole } from "../api";
import { fromLines, isEmpty, toLines, type Chosen } from "../domain/grid";
import { accessRefusal, accountLabel, grantPerson } from "../present";
import { AccessNavTabs } from "./access-head";
import { PermissionGrid } from "./permission-grid";
import { RoleDiff } from "./role-diff";
import { RoleHistory } from "./role-history";
import { RoleHolders } from "./role-holders";
import { RolePreview } from "./role-preview";
import { useReasons } from "./use-reasons";
import s from "./access.module.css";

const OTHER = "OTHER";
type RoleEditorTab = "permissions" | "holders" | "history";
type Draft = { name: string; description: string; grid: Chosen };
const sameLines = (a: Chosen, b: Chosen, cat: AccessCatalog) => JSON.stringify(toLines(a, cat.domains)) === JSON.stringify(toLines(b, cat.domains));

/** Who a change reaches, by name, and whether any of them already works under it (granted from setup). */
function useHolders(role: AccessRole | undefined) {
  const grants = useQuery({ ...grantsQuery({ role_id: role?.id ?? "" }), enabled: !!role?.holder_count });
  const accounts = useQuery(accountsQuery);
  const live: readonly AccessGrant[] = grants.data?.items ?? [];
  const holders = [...new Map(live.map((g) => [g.account_id, g])).values()];
  const names = holders.map((g) => accountLabel(grantPerson(g, accounts.data?.items ?? []), g.account_id, accounts.data?.items));
  return { grants, holders, accounts: accounts.data?.items ?? [], names: names.join(", "), now: live.some((g) => g.enforcement === "ENFORCED"), waiting: live.length > 0 && live.every((g) => g.enforcement === "PREPARED") };
}

function Editor({
  pageRead,
  title,
  cat,
  role,
  copy,
  setup,
  tab = "permissions",
  onTab,
}: {
  pageRead: ReadState;
  title: string;
  cat: AccessCatalog;
  role?: AccessRole;
  copy: boolean;
  setup: boolean;
  tab?: RoleEditorTab;
  onTab?: (next: RoleEditorTab) => void;
}) {
  const nav = useNavigate();
  const order = cat.domains.map((x) => x.domain);
  const start: Draft = role ? { name: copy ? t("access.role.copyName", { name: role.name_ko }) : role.name_ko, description: role.description ?? "", grid: fromLines(role.lines) } : { name: "", description: "", grid: {} };
  const [d, setD] = useState<Draft>(start);
  const [reason, setReason] = useState<Reason>({ code: null, memo: "" });
  const [tried, setTried] = useState(false);
  const reasons = useReasons();
  const modules = useQuery(modulesQuery);
  const exitRouted = usePolicyRouted("exit");
  const orgRouted = usePolicyRouted("org_structure");
  const routed = new Set([...(exitRouted ? ["exit"] : []), ...(orgRouted ? ["org_structure"] : [])]);
  const editing = role && !copy ? role : undefined;
  // Changing what a held role allows changes access for its holders now: it carries a reason and a passkey.
  const changed = !sameLines(d.grid, start.grid, cat);
  const held = !!editing && editing.holder_count > 0 && changed;
  // In setup the passkey stays but no reason is asked: the server records its own.
  const askWhy = held && !setup;
  const problems = !d.name.trim() || isEmpty(d.grid) || (askWhy && reasonProblem(reason, OTHER) !== null);
  const run = useCommand({
    run: () => {
      const body = { name_ko: d.name.trim(), description: d.description.trim() || null, lines: toLines(d.grid, cat.domains) };
      return editing ? updateRole(editing, body, changed, held ? { reason_code: askWhy ? reason.code! : undefined, reason_note: askWhy ? reason.memo.trim() || null : null } : undefined) : createRole(body);
    },
    invalidates: ACCESS_READS,
    announce: (r) => t("access.role.saved", { name: r.name_ko }),
    onSuccess: () => void nav({ to: "/access/roles" }),
  });
  const save = () => (problems ? setTried(true) : run.mutate(undefined));
  const holders = editing?.holder_count ?? 0;
  const who = useHolders(editing);
  const versions = useQuery({ ...roleVersionsQuery(editing?.id ?? ""), enabled: !!editing });
  const effect = !holders ? undefined
    : !who.grants.isSuccess ? (who.grants.isPending ? t("common.loading") : undefined)
    : !setup ? t("access.role.effect.live", { count: holders, names: who.names })
    : t(who.now ? "access.role.effect.setup" : "access.role.effect.golive", { count: holders, names: who.names });
  const back = { to: "/access/roles", label: t("access.role.back") } as const;
  const formSections = (
    <div className={s.stack}>
      <Card label={t("access.role.basics")}>
        <div className={s.two}>
          <Field label={t("access.role.name")} required error={tried && !d.name.trim() ? t("access.role.name.missing") : undefined}>
            {(p) => <TextInput {...p} value={d.name} maxLength={60} onChange={(e) => setD({ ...d, name: e.target.value })} />}
          </Field>
          <Field label={t("access.role.description")} required={false}>
            {(p) => <TextInput {...p} value={d.description} maxLength={200} onChange={(e) => setD({ ...d, description: e.target.value })} />}
          </Field>
        </div>
      </Card>
      <Card title={t("access.role.grid")} flush>
        <PermissionGrid domains={cat.domains} value={d.grid} routed={routed} payrollReady={moduleReady(modules.data, PAYROLL_MODULE)} onChange={(grid) => setD({ ...d, grid })} />
        {tried && isEmpty(d.grid) && <p className={`field__error ${s.pad}`} role="alert">{t("access.role.grid.missing")}</p>}
      </Card>
    </div>
  );

  if (!editing) {
    return (
      <WizardPattern
        q={pageRead}
        tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
        back={back}
        head={{
          title,
          crumbs: <Crumbs items={[<Link key="roles" to="/access/roles">{t("access.role.back")}</Link>]} current={title} />,
        }}
        body={formSections}
        aside={
          <Card title={t("access.preview.title")}>
            <div className={s.previewBody}>
              <RolePreview domains={cat.domains} grid={d.grid} routed={routed} />
            </div>
          </Card>
        }
        asideLabel={t("access.preview.title")}
        notice={<PasskeyError error={run.error} own={accessRefusal} />}
        actions={
          <>
            <Link to="/access/roles" className={buttonClass("ghost")}>{t("access.cancel")}</Link>
            <Button variant="primary" disabled={run.isPending} onClick={save}>{t("access.role.create")}</Button>
          </>
        }
      />
    );
  }

  return (
    <Tabs
      label={t("access.role.tab.label")}
      items={[
        { id: "permissions", label: t("access.role.tab.permissions") },
        { id: "holders", label: t("access.role.tab.holders"), count: editing.holder_count },
        { id: "history", label: t("access.role.tab.history"), count: versions.data?.length },
      ]}
      selected={tab}
      onSelect={(next) => onTab?.(next as RoleEditorTab)}
      renderLayout={(list, panels) => (
        <RecordPattern
          q={pageRead}
          tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
          back={back}
          head={{
            title,
            recordTitle: t("access.role.title.named", { title, name: editing.name_ko }),
            crumbs: <Crumbs items={[<Link key="roles" to="/access/roles">{t("access.role.back")}</Link>]} current={editing.name_ko} />,
            meta: (
              <>
                <Chip>{t("access.role.version", { version: editing.version })}</Chip>
                {editing.holder_count ? <Chip tone="ok">{t("access.roles.state.used")}</Chip> : <Chip>{t("access.roles.state.unused")}</Chip>}
              </>
            ),
            tabs: list,
          }}
          sections={panels}
          spine={
            tab === "permissions" ? (
              <aside className={s.preview} aria-labelledby="ac-preview">
                <h2 id="ac-preview">{t("access.preview.title")}</h2>
                <RolePreview domains={cat.domains} grid={d.grid} routed={routed} />
                {held && <RoleDiff before={start.grid} after={d.grid} order={order} />}
                {askWhy && <ReasonField label={t("access.role.reason")} codes={reasons.codes} other={OTHER} value={reason} onChange={setReason} memoMax={200} showErrors={tried} />}
                <ActionBar
                  notice={<PasskeyError error={run.error} own={accessRefusal} />}
                  consequence={effect}
                  actions={
                    <>
                      <Link to="/access/roles" className={buttonClass("ghost")}>{t("access.cancel")}</Link>
                      <Button variant="primary" disabled={run.isPending || Boolean(holders && !who.grants.isSuccess)} onClick={save}>{t(held ? "access.role.save.held" : "access.role.save")}</Button>
                    </>
                  }
                />
              </aside>
            ) : undefined
          }
        />
      )}
    >
      {(id) => id !== tab ? null : id === "permissions"
        ? formSections
        : id === "holders"
          ? <RoleHolders roleId={editing.id} roleName={editing.name_ko} accounts={who.accounts} />
          : <RoleHistory versions={versions} order={order} />}
    </Tabs>
  );
}

/** Role editor: a new role, a copy of one (`copy`), or an existing role (`roleId`). */
export function RoleEditorPage({ roleId, copy, tab, onTab }: { roleId?: string; copy?: string; tab?: RoleEditorTab; onTab?: (next: RoleEditorTab) => void }) {
  const cat = useQuery(catalogQuery);
  const me = useQuery(meQuery);
  // The pending frame and the editor each draw the access tabs: the page holds the tabs' reads across that swap, so
  // the reads the first frame started are neither cancelled nor sent again.
  useQuery(rolesQuery);
  useQuery(grantsQuery());
  useQuery(opsQuery);
  const source = roleId ?? copy;
  const role = useQuery({ ...roleQuery(source ?? ""), enabled: !!source });
  const title = roleId ? t("access.role.title.edit") : copy ? t("access.role.title.copy") : t("access.role.title.new");
  const setup = me.data?.phase === "SETUP";
  const pageRead = readGroup(source ? [cat, role] : [cat]);
  const back = { to: "/access/roles", label: t("access.role.back") } as const;

  if (!cat.data || (source && !role.data)) {
    return roleId ? (
      <RecordPattern
        q={pageRead}
        tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
        back={back}
        head={{ title }}
        sections={null}
      />
    ) : (
      <WizardPattern
        q={pageRead}
        tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
        back={back}
        head={{ title }}
        body={null}
        actions={null}
      />
    );
  }

  return (
    <Editor
      key={role.data ? `${role.data.id}:${role.data.version}` : "new"}
      pageRead={pageRead}
      title={title}
      cat={cat.data}
      role={role.data}
      copy={!roleId && Boolean(source)}
      setup={setup}
      tab={tab}
      onTab={onTab}
    />
  );
}
