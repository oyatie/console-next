// SPDX-License-Identifier: LicenseRef-Proprietary
import { createContext, useContext, useEffect, useRef, useState } from "react";
import type { LegalEntity, Workplace } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { labeled, RECORD_STATUS } from "../../../lib/labels";
import { useCommand } from "../../../lib/react/command";
import { LocalRefusal } from "../../../lib/refusal";
import { ENTITY_READS, type PlannedKind, readVersion, reviseWorkplace, withdrawPlanned } from "../api";
import { plannedDays, plannedWorkplace, type PlannedDay, type WorkplaceState } from "../domain/planned";
import { addressLine } from "../domain/view";
import { INFO_LABEL } from "../present";
import { useRecordLock } from "./use-record-lock";

type Dated = { version: number; effective_from: string; status?: string };
/**
 * What the rows of a record read of one of its states: each fact's label and text. `row: false`: the page has no row
 * for it. `given`: it follows from another record's change and is taken back with that one.
 */
export type Shown = Record<string, { label: string; value: string; row?: boolean; given?: boolean }>;
type Fact = Shown[string] & { key: string };
export type ShownDay = { from: string; facts: Fact[]; own: Fact[]; open: boolean };

/**
 * What is planned for a record, fact by fact, with the command that takes the last planned day back and its undo,
 * which plans the same state again (`again`, against the version the first command left).
 */
export function usePlanned<S extends Dated>({ e, kind, record, shows, manage = true, again }: {
  e: LegalEntity; kind: PlannedKind;
  record: { id: string; newest_version?: number; current?: S | null; scheduled?: readonly S[] };
  shows: (state: S) => Shown;
  /** The reader may change the record, beside what the page's own lock says. */
  manage?: boolean;
  again: (key: string, day: PlannedDay<S>, version: number) => Promise<unknown> | null;
}) {
  const [done, setDone] = useState<{ day: PlannedDay<S>; version: number; message: string; undone?: boolean } | null>(null);
  const stood = useRef<Element | null | undefined>(null);
  const lock = useRecordLock();
  const version = readVersion(record);
  // A view of another day tells that day only.
  const days = lock === "asof" || e.read_only ? [] : plannedDays(record).map((day) => {
    const [before, after] = [shows(day.before), shows(day.state)];
    const facts = Object.entries(after).filter(([k, f]) => f.value !== before[k]?.value).map(([key, f]) => ({ key, ...f }));
    return { ...day, facts, own: facts.filter((f) => !f.given) };
  });
  type Taken = { day: (typeof days)[number]; version: number };
  const take = useCommand({
    run: ({ day, version: read }: Taken, key: string) => withdrawPlanned(key, kind, record.id, { effective_from: day.from, expected_version: read }),
    invalidates: ENTITY_READS,
    settle: true,
    onSuccess: (_, { day, version: read }) => {
      const what = day.own.map((f) => f.label).join(", ");
      // Taking it back wrote the state that stands once more, as the next version.
      setDone({ day, version: read + 1, message: [t("entityRecord.planned.withdrawn", { date: fmtDate(day.from) }), what].filter(Boolean).join(" · ") });
    },
  });
  // The press goes with its line: the keyboard goes on from the row it stood in.
  const gone = !!done && !done.undone && !days.some((d) => d.from === done.day.from);
  useEffect(() => {
    if (gone && document.activeElement === document.body) stood.current?.querySelector("button")?.focus();
  }, [gone]);
  const undo = useCommand({
    run: async (d: NonNullable<typeof done>, key: string) => {
      const sent = again(key, d.day, d.version);
      if (!sent) throw new LocalRefusal(t("entityRecord.revise.restricted"));
      return sent;
    },
    invalidates: ENTITY_READS,
    settle: true,
    onSuccess: (_, d) => setDone({ ...d, undone: true, message: t("entityRecord.planned.restored", { date: fmtDate(d.day.from) }) }),
  });
  const error = take.error ?? undo.error;
  return {
    days: days as readonly ShownDay[],
    /** Offered: to who may change the record, on a page whose lock allows it or is not known yet. */
    offered: manage && (!lock || lock === "loading"),
    busy: take.isPending || undo.isPending,
    withdraw: (from: string, row: Element | null | undefined) => { stood.current = row; take.mutate({ day: days.find((d) => d.from === from)!, version }); },
    error,
    done: error ? null : done,
    undo: () => undo.mutate(done!),
    undoing: undo.isPending,
    dismiss: () => setDone(null),
  };
}
export type Plan = ReturnType<typeof usePlanned>;
/** The planned days that change nothing the page has a row for: they are told in one of their own. */
export const rowless = (plan: Plan | null) => plan?.days.filter((day) => day.facts.every((f) => f.row === false)) ?? [];

export const EntityPlan = createContext<Plan | null>(null);
/** What is planned for the company itself, for every card that shows one of its facts. */
export const useEntityPlan = () => useContext(EntityPlan);

const text = (v?: string | null) => v || t("entityOps.info.none");
const workplaceFacts = (c: WorkplaceState): Shown => ({
  name: { label: INFO_LABEL.name(), value: text(c.name) },
  address: { label: t("workplace.create.address"), value: text(addressLine(c.address)) },
  status: { label: t("workplace.field.status"), value: labeled(RECORD_STATUS, c.status).label },
  representative: { label: INFO_LABEL.representative(), value: text(c.representative_name) },
  product: { label: INFO_LABEL.product(), value: text(c.main_product) },
  phone: { label: INFO_LABEL.phone(), value: text(c.phone?.display) },
  fax: { label: INFO_LABEL.fax(), value: text(c.fax?.display) },
  email: { label: INFO_LABEL.email(), value: text(c.email) },
  mail: { label: INFO_LABEL.mail(), value: text(addressLine(c.mail_address)) },
});

export const useWorkplacePlan = (e: LegalEntity, w: Workplace, manage: boolean) => usePlanned<WorkplaceState>({
  e, kind: "workplace", record: w, shows: workplaceFacts, manage,
  again: (key, day, version) => { const body = plannedWorkplace(e, w, day, version); return body && reviseWorkplace(key, w.id, body); },
});
