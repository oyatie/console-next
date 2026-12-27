// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { inOrder } from "../../../lib/pure/in-order";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { orgStructureRef } from "../../../reference/entity/api";
import { PersonLabel } from "../../../reference/person/ui/person-label";
import { Banner } from "../../../ui/banner/banner";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { EmptyState } from "../../../ui/empty-state";
import { LongTable, type LongColumn } from "../../../ui/long-table/long-table";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { WizardPattern } from "../../../ui/patterns/wizard";
import { SearchField } from "../../../ui/search/search-field";
import { SelectField } from "../../../ui/select/select-field";
import { StepLine } from "../../../ui/step-line/step-line";
import { ACCESS_READS, accountPagesQuery, applyGrants, previewGrants, type AccessGrantPreview, type Account, type Batch } from "../api";
import { pickable } from "../domain/accounts";
import { blankLine, bulkBlock, grantOp, missing, ready, type DraftLine } from "../domain/grants";
import { rulesFor } from "../domain/grid";
import { flatten, type OrgNode } from "../domain/scope";
import { scopeLabel } from "../present";
import { AccessNavTabs } from "./access-head";
import { BulkForm, type BulkDraft } from "./bulk-form";
import { BulkPreview, BulkPreviewActions, BulkPreviewConsequence } from "./bulk-preview";
import { GrantReach } from "./grant-sheet-parts";
import { ScopeSheet } from "./scope-picker";
import { useAccessContext } from "./use-access-context";
import s from "./access.module.css";

const ALL = "*";

/**
 * Bulk grant wizard: pick accounts from the list, choose one role, scope, and end date for all,
 * review the per-person preview, and apply all or none with a single passkey confirmation.
 */
export function BulkPage() {
  const ctx = useAccessContext();
  const tree = useQuery(orgStructureRef);
  const today = todayKst();
  const [sel, setSel] = useState<Selection>(NO_SELECTION);
  const [find, setFind] = useState("");
  const [unit, setUnit] = useState(ALL);
  const [withPasskey, setWithPasskey] = useState(false);
  const [d, setD] = useState<BulkDraft>({ line: blankLine(crypto.randomUUID()), when: null, reason: { code: null, memo: "" } });
  const [tried, setTried] = useState(false);
  const [picking, setPicking] = useState(false);
  const [preview, setPreview] = useState<{ p: AccessGrantPreview; ids: string[] } | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [debounced, setDebounced] = useState("");
  useEffect(() => {
    const trimmed = find.trim();
    if (!trimmed) return;
    const timer = setTimeout(() => setDebounced(trimmed), 150);
    return () => clearTimeout(timer);
  }, [find]);
  const debouncedFind = find.trim() ? debounced : "";
  const accountPages = useInfiniteQuery(accountPagesQuery(debouncedFind, 100));
  const pagedAccounts = accountPages.data?.pages.flatMap((page) => page.items) ?? [];
  const serverTotal = accountPages.data?.pages[0]?.total;
  const sourceAccounts = accountPages.isError ? pagedAccounts : accountPages.data ? pagedAccounts : ctx.accounts;
  const offered = pickable(sourceAccounts, ctx.opsIds).filter((a) => a.id !== ctx.me);
  const roots = (tree.data?.entities ?? []) as OrgNode[];
  const units = inOrder([...new Set(offered.map((a) => a.employee_org_unit).filter((u): u is string => !!u))].sort(), flatten(roots).map((r) => r.node.name));
  const term = find.trim().toLowerCase();
  const rows = offered.filter(
    (a) =>
      (!term || debouncedFind === term || a.display_name.toLowerCase().includes(term) || (a.employee_number ?? "").toLowerCase().includes(term)) &&
      (unit === ALL || a.employee_org_unit === unit) &&
      (!withPasskey || a.has_passkey),
  );
  const ids = sel.kind === "ids" ? [...sel.ids] : [];
  const batch = (who: string[], line: DraftLine): Batch => ({
    operations: ready(line) ? who.map((id) => grantOp(id, line, ctx.setup && d.when === "SETUP")) : [],
    reason_code: ctx.setup ? undefined : d.reason.code!,
    reason_note: ctx.setup ? null : d.reason.memo.trim() || null,
  });
  const check = useCommand({ run: (who: string[]) => previewGrants(batch(who, d.line)), onSuccess: (p, who) => setPreview({ p, ids: who }) });
  const apply = useCommand({
    run: (_: undefined, key: string) => applyGrants(preview!.p.receipt_id, key),
    invalidates: ACCESS_READS,
    onSuccess: (out) => (setDone(t("access.bulk.done", { count: out.items.length })), setPreview(null), setSel(NO_SELECTION)),
  });
  const gaps = missing(d.line, [d.line], today);
  const block = bulkBlock({ picked: ids.length, gaps, setup: ctx.setup, when: d.when, reason: d.reason });
  const previewPicked = () => block ? setTried(true) : check.mutate(ids);
  const columns: LongColumn<Account>[] = [
    { id: "name", card: "title", rowHeader: true, header: t("access.col.name"), cell: (a: Account) => <bdi className={s.personCell}><PersonLabel person={a} peers={offered} /></bdi> },
    { id: "pk", card: "status", header: t("access.col.passkey"), width: 96, cell: (a: Account) => <Chip tone={a.has_passkey ? "ok" : "neutral"}>{t(a.has_passkey ? "access.account.passkey.yes" : "access.account.passkey.no")}</Chip> },
  ];
  const role = ctx.roles.find((r) => r.id === d.line.role_id);
  const scopeDisplay = d.line.scope ? scopeLabel(roots, d.line.scope) : "";
  const pageRead = readGroup([ctx.q, tree]);

  const dropRefused = () => {
    if (!preview) return;
    const keep = preview.ids.filter((_, i) => !preview.p.items.some((it) => it.index === i && it.outcome === "REFUSED"));
    setSel({ kind: "ids", ids: new Set(keep) });
    check.mutate(keep);
  };

  return (
    <WizardPattern
      q={pageRead}
      tabs={<AccessNavTabs failed={Boolean(pageRead.error)} />}
      back={{ to: "/access/grants", label: t("access.nav.grants") }}
      head={{
        title: t(preview ? "access.bulk.title.preview" : "access.bulk.title"),
        crumbs: <Crumbs items={[<Link key="grants" to="/access/grants">{t("access.nav.grants")}</Link>]} current={t("access.bulk.title")} />,
      }}
      steps={
        <StepLine
          label={t("access.bulk.title")}
          steps={[
            { key: "select", label: t("access.bulk.pick"), state: preview ? "done" : "current" },
            { key: "preview", label: t("access.bulk.preview.title"), state: preview ? "current" : "waiting" },
          ]}
        />
      }
      notes={done && <Banner live="polite">{done}{apply.data?.operation_id && <Link to="/requests/$id" params={{ id: apply.data.operation_id }}>{t("requestOutcome.open")}</Link>}</Banner>}
      body={
        preview ? (
          <BulkPreview
            preview={preview.p}
            accounts={sourceAccounts}
            role={role?.name_ko ?? ""}
            scope={scopeDisplay}
            end={d.line.end ?? ""}
            pending={apply.isPending || check.isPending}
            error={null}
            onBack={() => setPreview(null)}
            onDropRefused={dropRefused}
            onApply={() => apply.mutate(undefined)}
            hideBar
          />
        ) : (
          <Card flush>
            <div className={s.filters}>
              <SearchField label={t("access.bulk.find")} value={find} onChange={setFind} />
              {units.length > 0 && (
                <SelectField label={t("access.bulk.unit")} hideLabel required={false} options={[{ id: ALL, label: t("access.bulk.unit.all") }, ...units.map((u) => ({ id: u, label: u }))]} value={unit} onChange={setUnit} placeholder={t("access.bulk.unit.all")} />
              )}
              <ToggleButton look="chip" size="sm" pressed={withPasskey} onClick={() => setWithPasskey(!withPasskey)}>{t("access.bulk.withPasskey")}</ToggleButton>
            </div>
            {accountPages.isError && <QueryState q={accountPages} inline>{() => null}</QueryState>}
            <LongTable
              label={t("access.bulk.pick")}
              columns={columns}
              rows={rows}
              rowId={(a) => a.id}
              total={serverTotal}
              hasMore={Boolean(accountPages.hasNextPage)}
              loadingMore={accountPages.isFetchingNextPage}
              onLoadMore={() => { if (accountPages.hasNextPage && !accountPages.isFetchingNextPage) void accountPages.fetchNextPage(); }}
              mobileLayout="compact"
              empty={<EmptyState title={t("access.bulk.empty")} reason={t("access.bulk.empty.reason")} />}
              selection={sel}
              onSelectionChange={(next) => setSel(next.kind === "ids" ? next : { kind: "ids", ids: new Set(rows.map((a) => a.id)) })}
              countUnit="person"
            />
          </Card>
        )
      }
      aside={
        !preview && ctx.cat.data ? (
          <BulkForm roles={ctx.roles} cat={ctx.cat.data} setup={ctx.setup} today={today} value={d} onChange={setD} tried={tried} gaps={gaps} picked={ids.length} onPickScope={() => setPicking(true)} />
        ) : undefined
      }
      asideLabel={!preview ? t("access.bulk.what") : undefined}
      notice={<PasskeyError error={preview ? (apply.error ?? check.error) : check.error} />}
      consequence={preview ? <BulkPreviewConsequence preview={preview.p} accounts={sourceAccounts} role={role?.name_ko ?? ""} scope={scopeDisplay} reach={ctx.cat.data && <GrantReach lines={[d.line]} roles={ctx.roles} cat={ctx.cat.data} />} /> : undefined}
      actions={
        preview ? (
          <BulkPreviewActions preview={preview.p} pending={apply.isPending || check.isPending} onBack={() => setPreview(null)} onDropRefused={dropRefused} onApply={() => apply.mutate(undefined)} />
        ) : (
          <>
            <Link to="/access/grants" className={buttonClass("ghost")}>{t("access.cancel")}</Link>
            {block ? (
              <DisabledReason
                control={(p) => <Button variant="primary" {...p} onClick={(e) => { p.onClick(e); previewPicked(); }}>{t("access.bulk.preview", { count: ids.length })}</Button>}
                reason={t(block.id, block.params ? { label: t(block.params.label) } : undefined)}
              />
            ) : (
              <Button variant="primary" disabled={check.isPending} onClick={previewPicked}>{t("access.bulk.preview", { count: ids.length })}</Button>
            )}
          </>
        )
      }
      overlays={
        picking && ctx.cat.data ? (
          <ScopeSheet
            rules={rulesFor(ctx.cat.data.scope_kinds, role?.lines, ctx.cat.data.domains)}
            value={d.line.scope}
            subtitle={t("access.bulk.scopeFor", { count: ids.length })}
            onDone={(scope) => (setD({ ...d, line: { ...d.line, scope } }), setPicking(false))}
            onCancel={() => setPicking(false)}
          />
        ) : null
      }
    />
  );
}
