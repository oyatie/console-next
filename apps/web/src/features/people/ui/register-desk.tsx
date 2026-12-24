// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useCallback, useEffect, useId, useRef, type RefObject } from "react";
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

/** How long typing rests before the form takes the focus. */
const PAUSE = 500;
/** Whether nothing that takes keys holds the focus: a browser lets go of a field that became inert only a frame later, and a group is held rows being scrolled. */
const unfocused = () => document.activeElement === document.body || document.activeElement?.closest("[inert]") != null || document.activeElement?.role === "group";

/**
 * Runs `focus` at once or, while keys are being pressed with nothing focused (a send holds the fields, or the shell the
 * whole page around `form` as it opens), once they pause: those keys are lost, and a field that took the focus among them
 * would keep the end of a name. Whoever put the focus somewhere meanwhile keeps it. Returns its cancel.
 */
function useWhenQuiet(form: RefObject<HTMLElement | null>) {
  const lostKey = useRef(-PAUSE);
  // The link that led to a page still opening keeps the focus until the page can take it; keys pressed on it are lost too.
  const from = useRef<Element | null>(null);
  const closed = useCallback(() => form.current?.closest("[inert]") != null, [form]);
  const idle = useCallback(() => unfocused() || document.activeElement === from.current, []);
  useEffect(() => {
    const onKey = () => { if (idle() || closed()) lostKey.current = performance.now(); };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, [idle, closed]);
  return useCallback((focus: () => void) => {
    from.current = closed() ? document.activeElement : null;
    let timer = 0;
    const land = () => {
      const wait = closed() ? 20 : lostKey.current + PAUSE - performance.now();
      if (wait > 0) timer = window.setTimeout(land, wait);
      else if (!timer || idle()) focus();
    };
    land();
    return () => clearTimeout(timer);
  }, [idle, closed]);
}

/**
 * /people/new from the desktop width: who is due to start on the left, one person's rows in the middle, the duplicate
 * question on the right while there is one, and a foot that says what is missing or what registering does. The list steps
 * aside for the question where the three do not fit.
 */
export function RegisterDesk({ form: f, onInvite }: { form: RegisterForm; onInvite: (id: string) => void }) {
  const { reg, body, turn, cands, compared, pick } = f;
  const titleId = useId();
  const { ref, armed, dirty, held, requestClose, onInput } = useSheetDismiss<HTMLElement>({ onClose: f.onClose, pending: reg.isSending, dirty: f.dirty, page: true });
  // A send holds the rows, which drops the focus in them.
  const sentFrom = useRef<Element | null>(null);
  const submit = () => {
    sentFrom.current = unfocused() ? null : document.activeElement;
    f.submit();
  };
  // A field writes back what is typed in it before the key reaches the document; a focused radio never lets it through,
  // so there it is caught on the way in.
  const onRadio = () => document.activeElement?.matches('[type="radio"]');
  useKeys({ "registerDesk.save": submit }, { region: () => (onRadio() ? null : ref.current) });
  useKeys({ "registerDesk.save": submit }, { region: () => (onRadio() ? ref.current : null), capture: true });
  // The person whose rows have had the focus, given by the page or taken by whoever pressed a field first.
  const begun = useRef(-1);
  const whenQuiet = useWhenQuiet(ref);
  // Each person starts at the name, once the rows are free again. After a refusal the focus goes back where the send came
  // from, or to the name where that is gone; after a lost answer the rows stay held, so it goes to the check.
  useEffect(() => {
    if (reg.isSending) return;
    return whenQuiet(() => {
      if (begun.current !== turn) {
        begun.current = turn;
        return focusFirstInput(body);
      }
      if (!unfocused()) return;
      if (reg.isChecking) ref.current?.querySelector<HTMLElement>('[role="alert"] .btn--primary')?.focus();
      else if (sentFrom.current instanceof HTMLElement && sentFrom.current.isConnected) sentFrom.current.focus();
      else focusFirstInput(body);
    });
  }, [reg.isSending, reg.isChecking, turn, body, ref, whenQuiet]);

  const asked = cands.length > 0;
  const answer = pick.verdict === "same" ? t("register.dup.sameLabel", { number: compared?.employee_number ?? "—" }) : pick.verdict === "rehire" ? t("register.dup.rehireLabel") : t("register.foot.todo", { n: 1, list: t("register.dup.choice") });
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
        ...(asked ? [{ id: "dup", tone: "attention" as const, content: t("register.dup.title") }] : []),
      ]}
    >
      {() => (
        <div className={s.desk} data-sheet-grid-step data-asked={asked || undefined}>
          {/* The form is the work and draws first; the list's column is held for it. */}
          <Suspense fallback={<Pane edge="end" className={s.upcoming}>{null}</Pane>}><RegisterUpcoming today={f.today} /></Suspense>
          <section ref={ref} aria-labelledby={titleId} className={s.work} onInputCapture={onInput} onChangeCapture={onInput} onFocusCapture={() => { begun.current = turn; }}>
            <div ref={body} className={s.panes}>
              {/* Held rows take no focus, so the pane does: a long form is still scrolled from the keyboard. */}
              {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Scroll region needs keyboard access while its fields are inert. */}
              <div className={s.form} role="group" aria-label={t("register.one")} tabIndex={reg.isPending ? 0 : undefined}>
                <PaneHead title={t("register.one")} />
                <RegisterLast onInvite={f.canInvite ? onInvite : undefined} />
                <div inert={reg.isPending || undefined}><RegisterDeskForm form={f} /></div>
              </div>
              {asked && <Pane edge="start" className={s.aside}><Suspense fallback={null}><RegisterDeskDup form={f} whenQuiet={whenQuiet} /></Suspense></Pane>}
            </div>
            <ActionBar
              sticky
              notice={held ? <div role="status">{t("register.sending")}</div> : armed && dirty ? <div role="status">{t("register.unsaved")}</div> : reg.error && !f.openingRefused && (!asked || reg.isChecking) ? <RegisterError form={f} /> : undefined}
              consequence={f.hireRefusal ?? (asked && pick.verdict !== "other" ? <b>{answer}</b> : <RegisterFoot terse d={f.d} gaps={f.gaps} tried={f.tried} dup={false} place={f.placeText} status={f.status} setup={f.setup} />)}
              actions={<>
                <Check switch checked={f.createMore} onChange={f.setCreateMore}>{t("register.createMore")}</Check>
                <Button disabled={reg.isSending} onClick={requestClose}>{t("common.cancel")}</Button>
                <Button variant="primary" aria-disabled={f.incomplete} disabled={reg.isPending} onClick={submit}>{t("register.run.submit")}<Kbd keys={modHint("↵")} /></Button>
              </>}
            />
          </section>
        </div>
      )}
    </PatternShell>
  );
}
