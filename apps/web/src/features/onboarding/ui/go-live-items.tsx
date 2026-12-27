// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { GoLiveItem, GoLivePreview } from "@console/api/pending";
import { t } from "@console/i18n";
import { codeText } from "../../../lib/code-text";
import { Banner } from "../../../ui/banner/banner";
import { BlockedPanel } from "../../../ui/blocker/blocked-panel";
import { buttonClass } from "../../../ui/button/button-class";
import { SectionHead } from "../../../ui/card/section-head";
import { Chip } from "../../../ui/chip";
import { LongTable } from "../../../ui/long-table/long-table";
import { KeyValue } from "../../../ui/key-value/key-value";
import { signedInId, signedInName } from "../api";
import { recordFix, type GoLiveRecord } from "../domain/rail";
import { entitiesRef } from "../../../reference/entity/api";
import { entityName } from "../../../reference/entity/domain/names";
import { AcceptTerms } from "./terms";
import { AddPasskey } from "./add-passkey";
import { FixLink } from "./fix-link";
import { AssignEntity } from "./go-live-assign";
import s from "./go-live.module.css";

const itemText = (x: GoLiveItem) => codeText(`setup.golive.item.${x.code}`, x.code, { count: x.count ?? 0 });
/** What a blocker cleared in place now says: what is true, never the problem it had. */
const clearedText = (x: GoLiveItem) => codeText(`setup.golive.cleared.${x.code}`, t("setup.golive.cleared.other"));
const hasEmployeeRecords = (x: GoLiveItem) => x.records.length > 0 && x.records.every((r) => r.kind === "employee");

/** The people a line counts, closed by default: the line's count says how many, and a large import is hundreds of names. */
function EmployeeRecords({ x }: { x: GoLiveItem }) {
  return <details><summary>{t("setup.golive.people.show", { count: x.records.length })}</summary><LongTable label={itemText(x)} rows={x.records as GoLiveRecord[]} rowId={(r) => r.id} total={x.records.length}
    hasMore={false} onLoadMore={() => undefined} empty={t("setup.golive.details.none")}
    columns={[{ id: "person", header: t("setup.golive.details.person"), rowHeader: true, cell: (r) =>
      r.kind === "employee" ? <Link to="/people/$id" params={{ id: r.id }} className={buttonClass("ghost")}>{r.name}</Link> : r.name }]} /></details>;
}

/** The fix of each record a line counts, opened on that record (company-53), e.g. attach a registration for one named workplace. */
function RecordFixes({ x }: { x: GoLiveItem }) {
  const fix = codeText(`setup.fix.${x.remedy}`, t("setup.fix.open"));
  // Two records of one line under the same name (each legal entity's head office) are told apart by their legal entity.
  const entities = useQuery(entitiesRef).data?.items ?? [];
  const records = x.records as GoLiveRecord[];
  const named = (r: GoLiveRecord) => {
    const owner = records.some((o) => o !== r && o.name === r.name) && entities.find((e) => e.id === r.legal_entity_id);
    return owner ? `${r.name} · ${entityName(owner)}` : r.name;
  };
  if (hasEmployeeRecords(x)) return <>
    <FixLink code={x.remedy} />
    <EmployeeRecords x={x} />
  </>;
  return (
    <>
      {records.map((r) => {
        const target = recordFix(r, x.remedy ?? undefined);
        return target ? <Link key={r.id} {...target} className={buttonClass()}>{t("setup.golive.fixOf", { fix, name: named(r) })}</Link> : <KeyValue key={r.id} items={[{ key: r.id, label: t("setup.golive.details.place"), value: named(r) }]} />;
      })}
    </>
  );
}

/** What resolves a line: its records' own fixes, the terms or a passkey in place, else the screen where it is fixed. */
function Fixes({ x }: { x: GoLiveItem }) {
  if (x.remedy === "accept_terms") return <AcceptTerms />;
  // People with no legal entity are placed in one call from here, beside the list that names them.
  if (x.code === "entity_unknown_people") return <><AssignEntity /><RecordFixes x={x} /></>;
  if (x.remedy === "add_passkey") return <AddPasskey count={x.count ?? 0} />;
  if (x.records.length > 0) return <RecordFixes x={x} />;
  return <FixLink code={x.remedy} />;
}

/**
 * Compact blocker rows: what blocks go-live, its disclosed refusal code, owner, and direct remedy.
 * Blockers cleared in place collapse cleanly to a single resolved row without blank space. Only `owners` can accept the
 * service terms, so a colleague who may start operations sees who that is instead of an act the server refuses.
 */
export function Blockers({ items, changed = [], owners }: { items: GoLiveItem[]; changed?: string[]; owners?: GoLivePreview["owner_accounts"] }) {
  const [seen, setSeen] = useState(items);
  const fresh = items.filter((x) => !seen.some((y) => y.code === x.code));
  if (fresh.length > 0) setSeen([...seen, ...fresh]);
  if (seen.length === 0) return null;
  const you = signedInName() ?? t("setup.golive.you");
  // shortcut: a server that names no owner lets only the owner in; drop the fallback once every server sends the names.
  const forOwner = (x: GoLiveItem) => x.remedy === "accept_terms" && owners !== undefined && !owners.some((a) => a.id === signedInId());
  return (
    <section aria-labelledby="blockers" className={s.stack}>
      <SectionHead level={2} id="blockers">{t("setup.golive.blockers")}</SectionHead>
      <div className={s.blockerList}>
        {seen.map((x) => {
          const current = items.find((y) => y.code === x.code);
          return (
            <div key={x.code} data-blocker-row={x.code} data-changed={changed.includes(x.code) || undefined}>
              {changed.includes(x.code) && <Chip tone="warn">{t("setup.golive.changed")}</Chip>}
              {current ? (
                <BlockedPanel
                  compact
                  domain="onboarding"
                  code={current.code}
                  title={itemText(current)}
                  owner={t("setup.owner", { owner: forOwner(current) ? owners!.map((a) => a.name).join(", ") : you })}
                  actions={forOwner(current) ? <span className="muted">{t("setup.terms.ownerOnly")}</span> : hasEmployeeRecords(current) ? <FixLink code={current.remedy} /> : <Fixes x={current} />}
                >
                  {hasEmployeeRecords(current) ? <EmployeeRecords x={current} /> : undefined}
                </BlockedPanel>
              ) : (
                <Banner tone="ok" title={clearedText(x)} actions={<Chip tone="ok">{t("setup.golive.resolved")}</Chip>} />
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

/** What to look at before starting (it does not block), each with the fix for each record it counts. */
export function Warnings({ items, changed = [] }: { items: GoLiveItem[]; changed?: string[] }) {
  if (items.length === 0) return null;
  return (
    <section aria-labelledby="warnings" className={s.stack}>
      <SectionHead level={2} id="warnings">{t("setup.golive.warnings")}</SectionHead>
      <div className={s.blockerList}>
        {items.map((x) => (
          <div key={x.code} className={s.reminder}>
            <Banner tone="warn" title={<>{changed.includes(x.code) && <Chip tone="warn">{t("setup.golive.changed")}</Chip>}{itemText(x)}</>} actions={<Fixes x={x} />} />
          </div>
        ))}
      </div>
    </section>
  );
}
