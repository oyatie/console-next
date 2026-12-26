// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, useEffect, useLayoutEffect, useRef, useState } from "react";
import { getRouteApi, Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { todayKst } from "../../../lib/pure/today";
import type { useCan } from "../../../reference/authz/ui/use-can";
import { informs } from "../../../reference/org/api";
import { changeCommands, changeUnitId, me } from "../api";
import { changeRail, changeTitle, editableChange, nextStep, submittedText, type Names } from "../present";
import { useNote, type Note } from "./use-note";
import { useOrgRouted } from "./use-org-routed";

type Detail = components["schemas"]["OrgChangeDetail"];
const route = getRouteApi("/app/org/changes/$id");

/** What the form that opened this record did, as its receipt. */
export function arrivedNote(done: NonNullable<ReturnType<typeof route.useSearch>["done"]>, d: Detail, { title, routed, today }: { title: string; routed: boolean; today: string }): Note {
  if (done === "submitted") return { message: submittedText(d, title, routed, today, d.approvalSteps.find((x) => x.decision === "PENDING")), found: informs(d) };
  if (done === "redrafted") return { message: t("orgChange.receipt.redrafted", { code: d.code }), found: informs(d) };
  const saved = t("orgChange.receipt.drafted", { code: d.code });
  const left = done === "unread" ? t("org_change.refuse.warning_unacknowledged") : done === "busy" ? t("orgChange.busy") : done === "access" && t("orgChangeAccess.unkept");
  return left ? { tone: "danger", message: `${saved} · ${left}` } : { message: saved };
}

export function useOrgChangeRecord(d: Detail | undefined, n: Names, can: ReturnType<typeof useCan>) {
  const today = todayKst();
  const routed = useOrgRouted();
  const { note, show, clear } = useNote();
  const { unsent, done } = route.useSearch();
  const navigate = route.useNavigate();
  const [editing, setEditing] = useState(false);
  const editable = Boolean(d && editableChange(d, me()));
  // The latest answer stays up while the draft is checked again.
  const [answer, setAnswer] = useState<Detail>();
  // Every revision a check was asked on or answered for: read again later, it is not checked twice under a press on submit.
  const checked = useRef(new Set<string>());
  const preflight = useCommand({ run: () => changeCommands(d!.id).preflight(), onSuccess: (x) => { checked.current.add(x.updatedAt); setAnswer(x); } });
  const [asked, setAsked] = useState(false);
  const updatedAt = d?.updatedAt;
  // Before paint: the draft opens already being checked, so its submit button is never drawn and then moved by the answer.
  useLayoutEffect(() => {
    if (!editable || !updatedAt || preflight.isPending || checked.current.has(updatedAt)) return;
    checked.current.add(updatedAt);
    setAsked(true);
    preflight.mutate(undefined);
  }, [editable, updatedAt, preflight]);

  const detailId = d?.id;
  useEffect(() => {
    if (detailId) return focusSoon("change-title");
  }, [detailId]);

  const title = d ? changeTitle(d, n) : t("structure.tab.changes");
  useEffect(() => {
    if (!done || !d) return;
    void navigate({ search: (x) => ({ ...x, done: undefined }), replace: true });
    // A draft whose submit was blocked says so itself, with the blockers.
    if (unsent) return;
    const unit = changeUnitId(d);
    show({
      ...arrivedNote(done, d, { title, routed, today }),
      actions: unit ? createElement(Link, { to: "/org", search: { sel: unit } as never }, t("orgChange.receipt.backToOrg")) : undefined,
    });
  }, [done, unsent, d, title, show, navigate, routed, today]);

  const settling = asked && !answer && !preflight.error;
  const checking = settling || preflight.isPending;
  const { preflight: report, plannedSteps: planned } = (editable && !settling && (answer ?? d)) || {};
  const leftDraft = editing && !editable;
  const rail = d ? changeRail(d) : undefined;
  const unit = d ? changeUnitId(d) : undefined;
  const place = unit ? { sel: unit } : undefined;
  const s = d ? nextStep(d, { me: me(), can, today, routed }) : undefined;

  return {
    today,
    title,
    s,
    note,
    show,
    clear,
    unsent,
    editable,
    editing,
    setEditing,
    preflight,
    checking,
    settling,
    report,
    planned,
    leftDraft,
    rail,
    place,
  };
}
