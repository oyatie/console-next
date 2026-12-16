// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Lock } from "lucide-react";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { t, type MessageId } from "@console/i18n";
import { codeText } from "../../../lib/labels";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { goLivePreviewQuery, setupAccountsQuery, type SetupStepOwner } from "../api";
import { finished, fixFor, recordFix } from "../domain/rail";
import { FixLink } from "./fix-link";
import { AddPasskey } from "./add-passkey";
import { SecurityContact } from "./security-contact";
import { StepOwnerControl } from "./step-owner-control";

// shortcut: prerequisite remedy codes stand in for blocked_by until the checklist supplies the step key.
const WAITING_FOR: Record<string, MessageId> = { create_legal_entity: "setup.step.entity", create_workplace: "setup.step.workplace" };
/** What a finished step counts, in its own words. */
const COUNTED: Partial<Record<string, [MessageId, keyof ChecklistStep["counts"]]>> = {
  entity: ["setup.count.entity", "entities"], workplace: ["setup.count.workplace", "workplaces"],
  org: ["setup.count.org", "units"], employees: ["setup.count.employees", "people"],
};

/** One step as Home draws it: its row and, when open, its pane. Every value is the server's; nothing is guessed. */
export type StepParts = {
  step: ChecklistStep;
  n: number;
  title: string;
  group: string;
  /** What the step waits for, when an earlier step must come first. */
  waiting?: string;
  /** One line: the remedy and its count, what it waits for, or what it holds once finished. */
  status?: string;
  why?: string;
  /** Who does the step, as its row shows it: text, so the row's one control stays its action. */
  owner: ReactNode;
  /** The same in the step's pane, where an owner is assigned once step owners are released. */
  ownerFact: ReactNode;
  /** The step's one action, where the work is done; `primary` on the open step. */
  action: (o: { primary: boolean; sm: boolean }) => ReactNode;
  /** Other ways to do the step (paste, import), for its pane. */
  bulk: ReactNode[];
  skip?: "employees" | "roles" | "overtime";
  /** Facts the pane adds: what a role does once operating, what a skip leaves. */
  notes: string[];
  blockers?: ReactNode;
};

/**
 * Every step's parts, from the checklist and the reads its links need. `formDownload` is the import's form, handed in by
 * the route (one feature never imports another). `contact` opens the security-contact sheet, which this hook hosts.
 */
export function useStepParts(c: Checklist, formDownload?: ReactNode) {
  const [contact, setContact] = useState(false);
  const entities = useQuery(entitiesRef);
  // A workplace's own unit lets people be registered with no department; the org hint says which holds.
  const direct = useQuery(unitsQuery).data?.items.some((u) => u.kind === "SITE" && u.status === "ACTIVE") ?? false;
  const needsWorkplace = entities.data?.items.find((e) => !e.closed_on && !e.primary_workplace_id);
  // The entity list fallback waits for a fresh read: stale data (from before the entity existed) would point there.
  const settled = entities.isSuccess && (Boolean(needsWorkplace) || !entities.isFetching);
  const golive = c.steps.find((s) => s.key === "golive");
  const previewEnabled = golive?.state === "blocked" && golive.can_act;
  const preview = useQuery({ ...goLivePreviewQuery, enabled: previewEnabled });
  const blockers = previewEnabled && !preview.isError ? preview.data?.blockers : undefined;
  const ownersOn = useReleaseToggle("setup-step-owners");
  const accountsRead = useQuery({ ...setupAccountsQuery, enabled: ownersOn, retry: false });
  const accounts = (accountsRead.data?.items ?? []).filter((u) => u.is_active !== false).map((u) => ({ id: u.id, display_name: u.display_name }));

  const btn = (primary: boolean, sm: boolean) => buttonClass(primary ? "primary" : undefined, sm ? { size: "sm" } : undefined);
  const workplaceLink = (label: string, cls: string) => !settled ? null : needsWorkplace
    ? <Link to="/org/entities/$id/workplaces/new" params={{ id: needsWorkplace.id }} className={cls}>{label}</Link>
    : <Link to="/org/entities" className={cls}>{label}</Link>;
  const stepAction = (s: ChecklistStep, primary: boolean, sm: boolean): ReactNode => {
    const cls = btn(primary, sm);
    switch (s.key) {
      case "entity": return s.action === "add_registration" ? <FixLink code={s.action} primary={primary} sm={sm} /> : <Link to="/org/entities/new" className={cls}>{t("setup.action.entity")}</Link>;
      // Straight to the new workplace of the entity that has none; not offered until the entities are read.
      case "workplace": return workplaceLink(t("setup.action.workplace"), cls);
      case "org": return <Link to="/org" search={{}} className={cls}>{t("setup.action.org")}</Link>;
      // The seeded representative route resolves on its own; the only act is inviting someone who can also decide.
      case "approval": return null;
      case "overtime": return <FixLink code={s.action} primary={primary} sm={sm} />;
      // The contact store may not exist on this server yet: the remedy then says so, with no button.
      case "people": return s.remedy === "security_contact_store_pending" ? null : <Button size={sm ? "sm" : undefined} variant={primary ? "primary" : undefined} onClick={() => setContact(true)}>{t("setup.action.people")}</Button>;
      case "passkey": return <AddPasskey count={s.count ?? 0} primary={primary} sm={sm} />;
      // Before any workplace the one-person form has nowhere to place someone; the import creates what its roster names.
      case "employees": return s.action === "import_roster"
        ? <Link to="/people/import" className={cls}>{t("setup.action.import")}</Link>
        : <Link to="/people/new" search={{}} className={cls}>{t("setup.action.employees")}</Link>;
      case "roles": return <Link to="/access/roles/new" className={cls}>{t("setup.action.roles")}</Link>;
      // Blocked or not, the preview is where go-live is decided: it lists what still holds it, each with its fix.
      case "golive": return <Link to="/setup/go-live" className={cls}>{t("setup.action.golive")}</Link>;
    }
  };
  const remedyAction = (code: string, primary: boolean, sm: boolean): ReactNode =>
    code === "create_primary_workplace" || code === "create_workplace"
      ? workplaceLink(codeText(`setup.fix.${code}`, t("setup.fix.open")), btn(primary, sm))
      : <FixLink code={code} primary={primary} sm={sm} />;

  const parts = c.steps.map((s, i): StepParts => {
    const waitingFor = s.state === "blocked" ? WAITING_FOR[s.remedy ?? ""] : undefined;
    const waiting = waitingFor && t("setup.waiting", { step: t(waitingFor) });
    const counted = COUNTED[s.key];
    const people = s.key === "employees" && (s.counts.unplaced > 0 || s.counts.entity_unknown > 0)
      ? `${t("setup.stats.unplacedCount", { count: s.counts.unplaced })} · ${t("setup.stats.unknownCount", { count: s.counts.entity_unknown })}` : undefined;
    // People waiting for placement are counted before the remedy that names them: the count says how much is left.
    const status = waiting
      ?? (s.key === "golive" && s.state === "blocked" ? t("setup.golive.blocked", { count: s.count ?? 0 }) : undefined)
      ?? people
      ?? (s.remedy ? codeText(`setup.remedy.${s.remedy}`, t("setup.fix.open"), { count: s.count ?? 0 }) : undefined)
      ?? (s.key === "org" && s.skippable && s.state === "todo" ? t(direct ? "setup.org.placementDirect" : "setup.org.placementDept") : undefined)
      ?? (counted && finished(s) && s.counts[counted[1]] > 0 ? t(counted[0], { count: s.counts[counted[1]] }) : undefined);
    const perm = codeText(`setup.permission.${s.needs}`, s.needs);
    const assigned = (s as ChecklistStep & { owner?: SetupStepOwner | null }).owner;
    // Colour only for what needs a person: an unfinished step this viewer cannot do names who can; a finished one is quiet.
    const owner = s.can_act
      ? (ownersOn && assigned ? assigned.display_name : perm)
      : finished(s) ? <span className="muted"><Lock size={12} aria-hidden /> {perm}</span>
      : <Chip tone="warn"><Lock size={12} aria-hidden /> {t("setup.permissionNeeded", { permission: perm })}</Chip>;
    const acts = s.can_act && !waiting;
    const action = ({ primary, sm }: { primary: boolean; sm: boolean }) => !acts || s.state === "done" ? null
      : s.state === "attention" ? (fixFor(s.remedy) ? <FixLink code={s.remedy} primary={primary} sm={sm} /> : stepAction(s, primary, sm))
      : s.state === "blocked" && s.key !== "golive" && s.remedy ? remedyAction(s.remedy, primary, sm)
      : stepAction(s, primary, sm);
    const bulk = !acts || s.state === "done" ? [] : s.key === "entity" ? [
      <Link key="paste" to="/org/entities/bulk" search={{ mode: "paste" }} className={btn(false, true)}>{t("setup.path.paste")}</Link>,
      <Link key="import" to="/org/entities/bulk" search={{ mode: "import" }} className={btn(false, true)}>{t("setup.path.import")}</Link>,
    ] : s.key === "org" ? [
      <Link key="paste" to="/org/paste" className={btn(false, true)}>{t("setup.path.paste")}</Link>,
      <Link key="import" to="/org/import" className={btn(false, true)}>{t("setup.path.import")}</Link>,
    ] : s.key === "employees" ? [
      ...(formDownload ? [<span key="form">{formDownload}</span>] : []),
      ...(s.action !== "import_roster" ? [<Link key="import" to="/people/import" className={btn(false, true)}>{t("setup.action.import")}</Link>] : []),
      <Link key="sheet" to="/people/import" search={{ mode: "sheet" }} className={btn(false, true)}>{t("importEntry.open")}</Link>,
    ] : s.key === "roles" ? [
      <Link key="invite" to="/people" search={{ view: "accounts" }} className={btn(false, true)}>{t("setup.action.invite")}</Link>,
    ] : [];
    const skip = !acts ? undefined
      : s.key === "employees" && s.skippable && s.state === "todo" ? "employees"
      : s.key === "roles" && s.skippable && s.state !== "done" ? "roles"
      : s.key === "overtime" && s.skippable && s.state === "todo" ? "overtime" : undefined;
    const notes = s.key === "roles" ? [t("setup.roles.prepared"), ...(s.skippable && s.can_act ? [t("setup.skip.rolesConsequence")] : [])] : [];
    return {
      step: s, n: i + 1, title: codeText(`setup.step.${s.key}`, s.key), group: t(`setup.group.${s.group}`),
      waiting, status, why: codeText(`setup.why.${s.key}`, "") || undefined, owner, action, bulk, skip, notes,
      ownerFact: s.can_act && ownersOn ? <StepOwnerControl stepKey={s.key} perm={perm} owner={assigned} accounts={accounts} canAssign /> : owner,
      blockers: s.key === "golive" && blockers?.length ? <ul className="stack" data-setup-blockers>
        {blockers.slice(0, 5).map((b) => {
          const record = b.records[0];
          const fix = record && recordFix(record, b.remedy ?? undefined);
          // A fix another step's row already offers is not offered twice.
          const stepFix = c.steps.some((step) => step.key !== "golive" && fixFor(step.action)?.to === fixFor(b.remedy)?.to);
          return <li key={b.code} data-setup-blocker>
            {codeText(`setup.golive.item.${b.code}`, t("setup.golive.blockers"), { count: b.count ?? 0 })}{" "}
            {fix ? <Link {...fix}>{t("setup.golive.fixOf", { fix: codeText(`setup.fix.${b.remedy}`, t("setup.fix.open")), name: record.name })}</Link> : !stepFix && <FixLink code={b.remedy} sm />}
          </li>;
        })}
        {blockers.length > 5 && <li><Link to="/setup/go-live">{t("setup.golive.more", { count: blockers.length - 5 })}</Link></li>}
      </ul> : undefined,
    };
  });
  return { parts, contact: contact && <SecurityContact onClose={() => setContact(false)} /> };
}
