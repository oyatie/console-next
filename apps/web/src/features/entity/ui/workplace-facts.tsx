import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { LegalEntity, Workplace } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { codeText, labeled, RECORD_STATUS } from "../../../lib/labels";
import { Button, ToggleButton } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { RowActions } from "../../../ui/record-actions/record-actions";
import { useRecordLock } from "./use-record-lock";
import { checklistRef } from "../../../reference/entity/api";
import type { Place, StructureAct } from "../../../reference/org/domain/structure";
import { Facts, type Fact } from "../../../reference/org/ui/panel-shell";
import { OrderButtons } from "../../../reference/org/ui/order-buttons";
import { kindsQuery } from "../api";
import { addressLine, openingOf, registrationOf, registrationTodo, workplaceName } from "../domain/view";
import { INFO_LABEL, kindName, withholdingText } from "../present";
import { AttachHost } from "./workplace-attach-sheet";
import { WorkplaceRegistrationChangeHost } from "./workplace-registration-change";
import { WorkplaceCodeEdit } from "./workplace-code-edit";
import { WorkplaceEdit } from "./workplace-edit";
import type { InfoKey } from "./workplace-edit-fields";
import { Planned, PlannedOutcome, PlannedRest } from "./planned";
import { rowless, useWorkplacePlan } from "./use-planned";
import { SuspendedSince } from "./suspended-since";
import { WorkplaceMoveSheet } from "./workplace-move-sheet";
import { WorkplaceStatusSheet } from "./workplace-status";
import { Muted } from "../../../ui/muted/muted";

type Open = { k: "info"; field: InfoKey; clear?: boolean } | { k: "move" | "status" | "attach" | "code" | "changeReg" } | { k: "kind" | "primary" | "head" };

export function WorkplaceFacts({ e, w, place, onAct }: { e: LegalEntity; w: Workplace; place?: Place; onAct?: (a: StructureAct) => void }) {
  const [ordering, setOrdering] = useState(false);
  const [state, setOpen] = useState<Open | null>(null);
  const navigate = useNavigate();
  // Kind, primary/head-office and head are structure acts: their sheets live with the org chart (one host); from the entity page the row's
  // edit opens the chart with this workplace selected and that sheet open.
  const open = state?.k === "kind" || state?.k === "primary" || state?.k === "head" ? null : state;
  const structure = (act: "wp-kind" | "wp-primary" | "wp-head") => (onAct ? onAct(act) : void navigate({ to: "/org", search: { sel: w.id, act } }));
  const kinds = useQuery(kindsQuery).data?.items;
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const close = () => setOpen(null);
  const c = w.current;
  // A historical view (as-of) of the legal entity page draws no verbs, like the record's own fact rows.
  const asof = useRecordLock() === "asof";
  const manage = !asof && !e.read_only && !w.read_only && w.can_manage;
  const why = w.closed_on ? t("workplace.closed.noEdit") : undefined;
  const plan = useWorkplacePlan(e, w, Boolean(manage && !why));
  const row = (label: string, value: ReactNode, o: Open, extra?: { add?: boolean; enter?: boolean; correct?: boolean; clear?: boolean }): Fact => ({
    label,
    value,
    act: manage && (
      <RowActions
        field={label}
        edit={extra?.correct ? "correct" : extra?.enter ? "enter" : extra?.add ? "add" : "edit"}
        onEdit={() => (o.k === "kind" ? structure("wp-kind") : o.k === "primary" ? structure("wp-primary") : o.k === "head" ? structure("wp-head") : setOpen(o))}
        why={why}
        path={extra?.correct ? "correction" : setup ? "setup" : "revision"}
        end={extra?.clear && !why && o.k === "info" ? { verb: "clear", onPress: () => setOpen({ ...o, clear: true }) } : undefined}
      />
    ),
  });
  const none = <Muted>{t("entityOps.info.none")}</Muted>;
  const opening = openingOf(w);
  const info = (field: InfoKey, value: string | null | undefined) => row(INFO_LABEL[field](), <>{value || none}<Planned plan={plan} fact={field} /></>, { k: "info", field }, { clear: field === "mail" && Boolean(value) });
  const reg = registrationOf(e, w.registration_id);
  const filing = registrationOf(e, w.filing_registration_id);
  const roles = [w.is_primary && t("workplace.primary"), w.is_head_office && t("workplace.headOffice")].filter(Boolean).join(" · ");
  const st = labeled(RECORD_STATUS, c?.status ?? "CONTINUING");
  const wh = w.withholding;
  const basis = wh.basis ? codeText(`workplace.withholding.basis.${wh.basis}`, wh.basis) : wh.remedy ? codeText(`workplace.withholding.remedy.${wh.remedy}`, wh.remedy) : null;
  const siblings = place?.entity.children.filter((x) => x.kind === "WORKPLACE") ?? [];
  const rows: (Fact | false)[] = [
    info("name", workplaceName(w)),
    row(t("workplace.create.kind"), w.kind_code ? kindName(kinds, w.kind_code) : none, { k: "kind" }),
    w.is_abstract
      ? { label: t("workplace.create.address"), value: w.not_registered_reason?.label ?? none }
      : row(t("workplace.create.address"), <>{addressLine(c?.address) || none}<Planned plan={plan} fact="address" /></>, { k: "move" }),
    row(
      t("workplace.field.status"),
      <>
        <div className="row"><Chip tone={st.tone}>{st.label}</Chip><SuspendedSince c={c} /></div>
        <Planned plan={plan} fact="status" />
      </>,
      { k: "status" },
    ),
    row(t("orgStructure.wp.roles"), roles || none, { k: "primary" }),
    row(
      t("workplace.head.field"),
      w.head ? (
        <>
          {w.head.name}
          {w.head.concurrent && ` ${t("orgUnit.head.concurrent")}`}
          {w.head.since && <Muted> · {t("orgUnit.head.since", { date: fmtDate(w.head.since) })}</Muted>}
        </>
      ) : (
        none
      ),
      { k: "head" },
      w.head ? undefined : { enter: true },
    ),
    reg
      ? {
          label: t("workplace.field.regMode"),
          value: <span className="row"><span className="num">{reg.brn?.display ?? t("workplace.brnPending")}</span>{reg.holder_workplace_id === w.id && <Chip tone="ok">{t("orgStructure.wp.ownCert")}</Chip>}</span>,
          // The certificate is its own record on the legal entity page (its correction and suspension and closure live there);
          // a newly issued one is recorded from here too, where the certificate is shown (owner 2026-10-14): the link opens
          // the one certificate reissue sheet on the entity page.
          act: (
            <div className="row">
              {manage && !why && (
                <Button
                  variant="link"
                  onClick={() => setOpen({ k: "changeReg" })}
                  aria-label={t("uiRecordActions.of", { field: t("workplace.field.regMode"), verb: t("uiRecordActions.edit") })}
                >
                  {t("uiRecordActions.edit")}
                </Button>
              )}
              {manage && !why && !reg.closed_on && <Link to="/org/entities/$id" params={{ id: e.id }} search={{ as_of: e.as_of, known_at: e.known_at ?? undefined, wp: w.id, reissue: reg.id }} className="link" aria-label={t("entityReissue.actionOf", { brn: reg.brn?.display ?? "" })}>{t("entityReissue.action")}</Link>}
              {place && <Link to="/org/entities/$id" params={{ id: e.id }} search={{ as_of: e.as_of, known_at: e.known_at ?? undefined }} className="link">{t("orgStructure.open")}</Link>}
            </div>
          ),
        }
      : registrationTodo(w)
        ? row(t("workplace.field.regMode"), t("workplace.registration.prompt"), { k: "attach" }, { add: true })
        : { label: t("workplace.field.regMode"), value: w.not_registered_reason?.label ?? none },
    !reg && {
      label: t("workplace.filing.entityBasis"),
      value: filing?.brn?.display ?? none,
    },
    row(t("workplace.field.openedOn"), <span className="num">{opening.on ? fmtDate(opening.on) : none}</span>, { k: "info", field: "openedOn" }, opening.entered && opening.on ? { correct: true } : { enter: true }),
    info("representative", c?.representative_name),
    info("product", c?.main_product),
    info("phone", c?.phone?.display),
    info("fax", c?.fax?.display),
    info("email", c?.email),
    info("mail", c?.mail_address ? addressLine(c.mail_address) : null),
    !!place && siblings.length > 1 && {
      label: t("orgStructure.order.field"),
      value: t("orgStructure.order.place", { n: siblings.findIndex((x) => x.id === place.node.id) + 1, of: siblings.length, entity: place.entity.name }),
      act: manage && !why && place.entity.can_manage !== false ? (
        <>
          <ToggleButton size="sm" pressed={ordering} onClick={() => setOrdering(!ordering)}>{t("orgStructure.order.field")}</ToggleButton>
          <OrderButtons parent={place.entity} node={place.node} kind="WORKPLACE" editing={ordering} />
        </>
      ) : null,
    },
    row(t("workplace.code.field"), w.code ? <span className="num">{w.code}</span> : <Muted>{t("workplace.code.none")}</Muted>, { k: "code" }),
    {
      label: t("workplace.create.withholding"),
      value: <>{withholdingText(w.withholding)}{basis && <> <Muted>· {basis}</Muted></>}</>,
    },
    rowless(plan).length > 0 && { label: t("entityRecord.history.scheduledWhat"), value: <PlannedRest plan={plan} /> },
  ];
  return (
    <>
      <Facts rows={rows} />
      <PlannedOutcome plan={plan} />
      {open?.k === "code" && <WorkplaceCodeEdit w={w} onDone={close} />}
      {open?.k === "info" && <WorkplaceEdit e={e} w={w} field={open.field} clear={open.clear} setup={setup} onClose={close} />}
      {open?.k === "move" && <WorkplaceMoveSheet e={e} w={w} setup={setup} onClose={close} />}
      {open?.k === "status" && <WorkplaceStatusSheet e={e} w={w} onClose={close} />}
      {open?.k === "attach" && <AttachHost entityId={e.id} workplaceId={w.id} onClose={close} />}
      {open?.k === "changeReg" && <WorkplaceRegistrationChangeHost entityId={e.id} workplaceId={w.id} onClose={close} />}
    </>
  );
}
