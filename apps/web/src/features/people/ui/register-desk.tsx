// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useId, useRef } from "react";
import { Link } from "@tanstack/react-router";
import { X } from "lucide-react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { modHint } from "../../../lib/mod-hint";
import type { ReadState } from "../../../lib/react/query-view";
import { useKeys } from "../../../lib/react/use-keys";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button, Check } from "../../../ui/button/button";
import { Kbd } from "../../../ui/kbd/kbd";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { Pane } from "../../../ui/pane-grid/pane";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { PatternShell } from "../../../ui/patterns/pattern-shell";
import { useSheetDismiss } from "../../../ui/sheet/sheet-dismiss";
import { RegisterDeskForm } from "./register-desk-form";
import { RegisterError } from "./register-error";
import { RegisterFoot } from "./register-foot";
import { RegisterModes } from "./register-modes";
import { RegisterLast } from "./register-last";
import { focusFirstInput, type RegisterForm } from "./use-register-form";
import s from "./register-desk.module.css";

const RegisterUpcoming = lazy(() => chunk(import("./register-upcoming")).then((m) => ({ default: m.RegisterUpcoming })));
const RegisterDeskDup = lazy(() => chunk(import("./register-desk-dup")).then((m) => ({ default: m.RegisterDeskDup })));

// The form draws at once: its places load inside it, and a send made before they land waits for them.
const READY: ReadState = { isPending: false, error: null, data: true, refetch: () => undefined };

/**
 * /people/new from the desktop width: who is due to start on the left, one person's rows in the middle, the duplicate
 * question on the right while there is one, and a foot that says what is missing or what registering does. The list steps
 * aside for the question where the three do not fit.
 */
export function RegisterDesk({ form: f, onInvite }: { form: RegisterForm; onInvite: (id: string) => void }) {
  const { reg, body, turn, cands, pick } = f;
  const titleId = useId();
  const { ref, armed, dirty, requestClose, onInput } = useSheetDismiss<HTMLElement>({ onClose: f.onClose, pending: reg.isSending, dirty: f.dirty, nativeEscape: true });
  // A send holds the rows, which drops the focus in them.
  const sentFrom = useRef<Element | null>(null);
  const submit = () => {
    sentFrom.current = document.activeElement;
    f.submit();
  };
  // A field writes back what is typed in it before the key reaches the document; a focused radio never lets it through,
  // so there it is caught on the way in.
  const onRadio = () => document.activeElement?.matches('[type="radio"]');
  useKeys({ "registerDesk.save": submit }, { region: () => (onRadio() ? null : ref.current) });
  useKeys({ "registerDesk.save": submit }, { region: () => (onRadio() ? ref.current : null), capture: true });
  const busy = reg.isSending || reg.isChecking;
  const begun = useRef(-1);
  // Each person starts at the name, once the rows are free again; a refusal gives the focus back where the send came from.
  useEffect(() => {
    if (busy) return;
    if (begun.current !== turn) {
      begun.current = turn;
      focusFirstInput(body);
    } else if (sentFrom.current instanceof HTMLElement && document.activeElement === document.body) sentFrom.current.focus();
  }, [busy, turn, body]);

  const asked = cands.length > 0;
  const answer = pick.verdict === "same" ? t("register.dup.sameLabel", { number: cands[0]?.employee_number ?? "—" }) : pick.verdict === "rehire" ? t("register.dup.rehireLabel") : t("register.foot.todo", { n: 1, list: t("register.dup.choice") });
  return (
    <PatternShell
      pattern="wizard"
      floorplan="P-04"
      q={READY}
      queryLayout="form"
      back={{ to: "/people", label: t("people.title") }}
      head={{
        title: t("register.title"), titleId,
        crumbs: <Crumbs items={[<Link key="people" to="/people" search={{}}>{t("people.title")}</Link>]} />,
        filters: <RegisterModes current="one" />,
        tools: <Button size="sm" disabled={reg.isSending} onClick={requestClose}><X size={14} aria-hidden />{t("register.close")}</Button>,
      }}
      statusSegments={[
        { id: "scope", tone: "strong", content: `${t("register.title")} · ${t("register.mode.one")}` },
        ...(f.placeText ? [{ id: "place", content: f.placeText }] : []),
        ...(asked ? [{ id: "dup", tone: "attention" as const, content: t("register.dup.title", { n: cands.length }) }] : []),
      ]}
    >
      {() => (
        <div className={s.desk} data-sheet-grid-step data-asked={asked || undefined}>
          {/* The form is the work and draws first; the list's column is held for it. */}
          <Suspense fallback={<Pane edge="end" className={s.upcoming}>{null}</Pane>}><RegisterUpcoming today={f.today} /></Suspense>
          <section ref={ref} aria-labelledby={titleId} className={s.work} onInputCapture={onInput} onChangeCapture={onInput}>
            <div ref={body} className={s.panes}>
              <div className={s.form}>
                <PaneHead title={t("register.one")} />
                <RegisterLast onInvite={f.canInvite ? onInvite : undefined} />
                <div inert={busy || undefined}><RegisterDeskForm form={f} /></div>
              </div>
              {asked && <Pane edge="start" className={s.aside}><Suspense fallback={null}><RegisterDeskDup form={f} /></Suspense></Pane>}
            </div>
            <ActionBar
              sticky
              notice={armed && dirty ? <div role="status">{t("composer.unsaved")}</div> : reg.error && !f.openingRefused && !asked ? <RegisterError form={f} /> : undefined}
              consequence={f.hireRefusal ?? (asked && pick.verdict !== "other" ? <b>{answer}</b> : <RegisterFoot terse d={f.d} gaps={f.gaps} tried={f.tried} dup={false} place={f.placeText} status={f.status} setup={f.setup} />)}
              actions={<>
                <Check switch checked={f.createMore} onChange={f.setCreateMore}>{t("register.createMore")}</Check>
                <Button disabled={reg.isSending} onClick={requestClose}>{t("common.cancel")}</Button>
                <Button variant="primary" aria-disabled={f.incomplete} disabled={busy} onClick={submit}>{t("register.run.submit")}<Kbd keys={modHint("↵")} /></Button>
              </>}
            />
          </section>
        </div>
      )}
    </PatternShell>
  );
}
