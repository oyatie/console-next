// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { t, type MessageId } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { codeText } from "../../../lib/labels";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Chip } from "../../../ui/chip";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { StatRow } from "../../../ui/key-value/key-value";
import { entitiesRef } from "../../../reference/entity/api";
import { currentStep, SetupRail, type SetupStepView } from "../../../ui/setup-rail/setup-rail";
import { goLivePreviewQuery, SETUP_READS, setupAccountsQuery, skipStep, type SetupStepOwner } from "../api";
import { fixFor, grouped, recordFix } from "../domain/rail";
import { FixLink } from "./fix-link";
import { AddPasskey } from "./add-passkey";
import { SetupBulk } from "./setup-bulk";
import { StartOver } from "./start-over";
import { onboardingError } from "../present";
import { SecurityContact } from "./security-contact";
import { StepOwnerControl } from "./step-owner-control";
import { unitsQuery } from "../../../reference/org/api";

// shortcut: prerequisite remedy codes stand in for blocked_by until the checklist supplies the step key.
const WAITING_FOR: Record<string, MessageId> = { create_legal_entity: "setup.step.entity", create_workplace: "setup.step.workplace" };

/**
 * Home keeps the server's step order, states and available actions in one setup rail. `formDownload` is the import's
 * form download, handed in by the route: one feature never imports another.
 */
export function SetupHome({ c, formDownload }: { c: Checklist; formDownload?: ReactNode }) {
  const [contact, setContact] = useState(false);
  const skip = useCommand({ run: skipStep, invalidates: SETUP_READS });
  const entities = useQuery(entitiesRef);
  // A workplace's own unit (decision #14) lets people be registered with no department; the org hint says which holds.
  const direct = useQuery(unitsQuery).data?.items.some((u) => u.kind === "SITE" && u.status === "ACTIVE") ?? false;
  const needsWorkplace = entities.data?.items.find((e) => !e.closed_on && !e.primary_workplace_id);
  // The entity list fallback waits for a fresh read: stale data (from before the entity existed) would point there.
  const settled = entities.isSuccess && (Boolean(needsWorkplace) || !entities.isFetching);
  const current = currentStep(c.steps);
  const golive = c.steps.find(s => s.key === "golive");
  const previewEnabled = golive?.state === "blocked" && golive.can_act;
  const preview = useQuery({ ...goLivePreviewQuery, enabled: previewEnabled });
  const blockers = previewEnabled && !preview.isError ? preview.data?.blockers : undefined;
  const orgAllowed = c.steps.some((s) => s.key === "org" && s.can_act);
  const stepOwnersEnabled = useReleaseToggle("setup-step-owners");
  const accountsRead = useQuery({ ...setupAccountsQuery, enabled: stepOwnersEnabled, retry: false });
  const activeAccounts = (accountsRead.data?.items ?? [])
    .filter((u) => u.is_active !== false)
    .map((u) => ({ id: u.id, display_name: u.display_name }));
  const action = (s: ChecklistStep): ReactNode => {
    const variant = s.key === current ? "primary" : undefined;
    switch (s.key) {
      case "entity": return s.action === "add_registration" ? <FixLink code={s.action} primary={s.key === current} /> : <Link to="/org/entities/new" className={buttonClass(variant)}>{t("setup.action.entity")}</Link>;
      case "workplace":
        // Straight to the new workplace of the entity that has none (the usual first run); otherwise the entity list.
        // Not offered until the entities are read, so the link never changes under the pointer.
        if (!settled) return null;
        return needsWorkplace ? (
          <Link to="/org/entities/$id/workplaces/new" params={{ id: needsWorkplace.id }} className={buttonClass(variant)}>{t("setup.action.workplace")}</Link>
        ) : (
          <Link to="/org/entities" className={buttonClass(variant)}>{t("setup.action.workplace")}</Link>
        );
      case "org": return <Link to="/org" search={{}} className={buttonClass(variant)}>{t("setup.action.org")}</Link>;
      // The seeded representative route resolves on its own; the only act here is inviting someone who can also decide.
      case "approval": return null;
      case "overtime": return <FixLink code={s.action} primary={s.key === current} />;
      // The contact store (#7) may not exist on this server yet: the remedy then says so, with no button.
      case "people": return s.remedy === "security_contact_store_pending" ? null : <Button variant={variant} onClick={() => setContact(true)}>{t("setup.action.people")}</Button>;
      // governance-20: one more passkey, added here in one press (a step-up with the one this account holds).
      case "passkey": return <AddPasskey count={s.count ?? 0} primary={s.key === current} />;
      // Before any workplace the one-person form has nowhere to place someone; the import creates what its roster names.
      case "employees": return s.action === "import_roster"
        ? <Link to="/people/import" className={buttonClass(variant)}>{t("setup.action.import")}</Link>
        : <Link to="/people/new" search={{}} className={buttonClass(variant)}>{t("setup.action.employees")}</Link>;
      case "roles": return <Link to="/access/roles/new" className={buttonClass(variant)}>{t("setup.action.roles")}</Link>;
      case "golive": return s.state === "blocked" ? <DisabledReason
        control={p => <Button {...p} variant={variant}>{t("setup.golive.start")}</Button>}
        reason={t("setup.golive.blocked", { count: s.count ?? 0 })}
      /> : <Link to="/setup/go-live" className={buttonClass(variant)}>{t("setup.action.golive")}</Link>;
    }
  };
  // A step blocked on the missing workplace links to that workplace's form too, once the entities are read.
  const remedy = (code: string, primary: boolean): ReactNode => {
    if (code !== "create_primary_workplace" && code !== "create_workplace") return <FixLink code={code} primary={primary} />;
    if (!settled) return null;
    if (!needsWorkplace) return <FixLink code={code} primary={primary} />;
    return <Link to="/org/entities/$id/workplaces/new" params={{ id: needsWorkplace.id }} className={buttonClass(primary ? "primary" : undefined)}>{codeText(`setup.fix.${code}`, t("setup.fix.open"))}</Link>;
  };
  const view = (s: ChecklistStep): SetupStepView => {
    const waiting = s.state === "blocked" ? WAITING_FOR[s.remedy ?? ""] : undefined;
    const detail = s.remedy
      ? codeText(`setup.remedy.${s.remedy}`, t("setup.fix.open"), { count: s.count ?? 0 })
      : s.key === "org" && s.skippable && s.state === "todo" ? t(direct ? "setup.org.placementDirect" : "setup.org.placementDept") : s.key === "passkey" && s.state !== "done" ? t("setup.passkey.why") : undefined;
    const blockedCount = s.key === "golive" && s.state === "blocked" && (s.count ?? 0) > 0
      ? t("setup.golive.blocked", { count: s.count ?? 0 })
      : undefined;
    const line = s.key === "golive" ? blockedCount : detail;
    const title = codeText(`setup.step.${s.key}`, s.key);
    const target = fixFor(s.remedy) ?? fixFor(s.action);
    const collapsed = s.key !== current;
    const counts = s.key === "employees" ? <Chip tone="warn">{t("setup.stats.unplacedCount", { count: s.counts.unplaced })} · {t("setup.stats.unknownCount", { count: s.counts.entity_unknown })}</Chip> : undefined;
    const perm = codeText(`setup.permission.${s.needs}`, s.needs);
    const assignedOwner = (s as ChecklistStep & { owner?: SetupStepOwner | null }).owner;
    return {
      key: s.key,
      // A closed workplace step opens where its action would: the form of the legal entity that has no workplace.
      title: !collapsed || !s.can_act || waiting ? title
        : s.key === "workplace" && !s.remedy && needsWorkplace ? <Link to="/org/entities/$id/workplaces/new" params={{ id: needsWorkplace.id }}>{title}</Link>
        : target ? <Link {...target}>{title}</Link> : title,
      collapsed,
      locked: !s.can_act,
      state: s.state,
      owner: stepOwnersEnabled ? (
        s.can_act ? (
          <StepOwnerControl
            stepKey={s.key}
            perm={perm}
            owner={assignedOwner}
            accounts={activeAccounts}
            canAssign={s.can_act}
          />
        ) : (
          <>
            <Chip tone="warn">{t("setup.permissionNeeded", { permission: perm })}</Chip>
            {assignedOwner ? (
              <>
                {" · "}
                <bdi>{t("setup.owner", { owner: assignedOwner.display_name })}</bdi>
              </>
            ) : null}
          </>
        )
      ) : s.can_act ? (
        t("setup.owner", { owner: perm })
      ) : (
        <Chip tone="warn">{t("setup.permissionNeeded", { permission: perm })}</Chip>
      ),
      detail: collapsed ? counts ?? line : <>
        <small>{codeText(`setup.why.${s.key}`, "")}</small>
        {s.key === "roles" && <><Chip>{t("setup.roles.prepared")}</Chip>
          {(s.skippable || s.remedy === "roles_skipped") && <Chip>{t("setup.skip.rolesConsequence")}</Chip>}</>}
        {counts}
        {/* Every open step keeps the line for its reason, held blank without one, so it is as tall without a reason as
            with a one-line one: a change made elsewhere that hands the open step between two such steps moves no row. */}
        {s.state !== "blocked" && <><br /><span>{line ?? "\u00a0"}</span></>}
      </>,
      // Done with something to look at: the action is the fix (when it has a screen), not the step's first act again.
      blocker: s.state === "blocked" ? <>
        {waiting ? t("setup.waiting", { step: t(waiting) }) : s.key === "golive" && !collapsed && s.can_act ? undefined : line}
        {s.key === "golive" && blockers && <ul data-setup-blockers>
          {blockers.slice(0, 5).map((b) => {
            const text = codeText(`setup.golive.item.${b.code}`, t("setup.golive.blockers"), { count: b.count ?? 0 });
            const record = b.records[0];
            const fix = record && recordFix(record, b.remedy ?? undefined);
            const stepFix = c.steps.some(step => step.key !== "golive" && fixFor(step.action)?.to === fixFor(b.remedy)?.to);
            return <li key={b.code} data-setup-blocker>
              {text}{fix ? <Link {...fix}>{t("setup.golive.fixOf", { fix: codeText(`setup.fix.${b.remedy}`, t("setup.fix.open")), name: record.name })}</Link> : !stepFix && <FixLink code={b.remedy} />}
            </li>;
          })}
          {blockers.length > 5 && <li><Link to="/setup/go-live">{t("setup.golive.more", { count: blockers.length - 5 })}</Link></li>}
        </ul>}
      </> : undefined,
      action: s.can_act && !waiting ? (s.state === "attention" && fixFor(s.remedy) ? <FixLink code={s.remedy} /> : action(s)) : undefined,
      remedy: s.can_act && !waiting && s.remedy && s.key !== "golive" ? remedy(s.remedy, false) : undefined,
      secondary:
        !s.can_act || waiting ? undefined : s.key === "overtime" && s.skippable && s.state === "todo" ? (
          <Button variant="ghost" onClick={() => skip.mutate("overtime")}>{t("setup.skip.overtime")}</Button>
        ) : s.key === "roles" && s.state !== "done" ? (
          <><Link to="/people" search={{ view: "accounts" }} className={buttonClass()}>{t("setup.action.invite")}</Link>
            {s.skippable && <Button variant="ghost" onClick={() => skip.mutate("roles")}>{t("setup.skip.roles")}</Button>}</>
        ) : s.key === "entity" ? (
          <><Link to="/org/entities/bulk" search={{ mode: "paste" }} className={buttonClass()}>{t("setup.path.paste")}</Link>
            <Link to="/org/entities/bulk" search={{ mode: "import" }} className={buttonClass()}>{t("setup.path.import")}</Link></>
        ) : s.key === "employees" && s.state !== "done" ? (
          <>
            {formDownload}
            {s.action !== "import_roster" && <Link to="/people/import" className={buttonClass()}>{t("setup.action.import")}</Link>}
            <Link to="/people/import" search={{ mode: "sheet" }} className={buttonClass()}>{t("importEntry.open")}</Link>
            {s.skippable && s.state !== "attention" && <Button variant="ghost" onClick={() => skip.mutate("employees")}>{t("setup.skip.employees")}</Button>}
          </>
        ) : s.key === "org" ? (
          <><Link to="/org/paste" className={buttonClass()}>{t("setup.path.paste")}</Link>
            <Link to="/org/import" className={buttonClass()}>{t("setup.path.import")}</Link>
            {s.skippable && s.state === "todo" && <Button variant="ghost" onClick={() => skip.mutate("org")}>{t("setup.skip.org")}</Button>}</>
        ) : undefined,
    };
  };
  const rail = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = rail.current;
    if (!el) return;
    const openStep = (e: KeyboardEvent) => {
      if (e.key !== "Enter" || e.defaultPrevented || e.isComposing) return;
      if (e.target instanceof HTMLElement && e.target.matches("[data-step]")) {
        const firstAction = e.target.querySelector<HTMLElement>("a, button:not(:disabled)");
        if (firstAction) { e.preventDefault(); firstAction.click(); }
      }
    };
    el.addEventListener("keydown", openStep);
    return () => el.removeEventListener("keydown", openStep);
  }, []);
  return (
    <div ref={rail} role="group" aria-label={t("setup.title")}>
      <StatRow label={t("setup.stats.label")} items={[...(["people", "placed", "unplaced", "entity_unknown"] as const).map((key) => ({
        key, label: t(`setup.stats.${key}`), value: fmtNumber(c.summary[key]),
      })), ...(c.steps[0] ? (["entities", "workplaces", "units"] as const).map((key) => ({
        key, label: t(key === "entities" ? "setup.golive.details.legal_entity" : key === "workplaces" ? "setup.golive.details.workplace" : "setup.golive.details.units"), value: fmtNumber(c.steps[0]!.counts[key]),
      })) : [])]} />
      <SetupRail
        // Home's own heading already greets the person by name.
        title={t("setup.title")}
        summary={orgAllowed ? <Link to="/org/history">{t("setup.bulk.history")}</Link> : undefined}
        groups={grouped(c).map(g => ({ key: g.key, title: t(`setup.group.${g.key}`), steps: g.steps.map(view) }))}
      />
      <SetupBulk allowed={orgAllowed} />
      {orgAllowed && <StartOver />}
      <CommandError error={skip.error} own={onboardingError} />
      {contact && <SecurityContact onClose={() => setContact(false)} />}
    </div>
  );
}
