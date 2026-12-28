// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { isMessageId, t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { PasskeyError } from "../../../lib/react/passkey-error";
import type { InviteWithRolesSlotProps } from "../../../reference/authz/ui/use-invite-roles-slot";
import { orgStructureRef } from "../../../reference/entity/api";
import { personName } from "../../../reference/person/present";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { ReasonField } from "../../../ui/reason/reason-field";
import { reasonProblem, type Reason } from "../../../ui/reason/reason";
import { catalogQuery, meQuery as myAccessQuery, rolesQuery } from "../api";
import {
  createAccessInvite,
  INVITE_WITH_ROLES_INVALIDATES,
  previewAccessInvite,
  type CreateAccessInviteBody,
  type PreviewAccessInviteResponse,
} from "../api/access-invite";
import { blankLine, endToWire, missing, ready, startProblem, startToWire, type DraftLine, type Start } from "../domain/grants";
import { rulesFor } from "../domain/grid";
import type { OrgNode } from "../domain/scope";
import { accessRefusal, refusalText, scopeLabel } from "../present";
import { GrantLine } from "./grant-line";
import { GrantReach } from "./grant-reach";
import { StartPick } from "./grant-sheet-parts";
import { ScopeSheet } from "./scope-picker";
import { useReasons } from "./use-reasons";
import accessStyles from "./access.module.css";

const OTHER = "OTHER";

class InviteRefused extends Error {
  constructor(readonly preview: PreviewAccessInviteResponse) {
    super("invite_preview_refused");
  }
}

const ownInviteError = (code: string) => {
  const id = `accounts.code.${code}`;
  return isMessageId(id) ? t(id) : accessRefusal(code);
};

export function InviteWithRolesSheet({
  accountFields,
  displayName,
  employeeId,
  normalizedLogin,
  accountBlockedWhy,
  onTriedAccount,
  onFocusInvalid,
  onClose,
  onIssued,
}: InviteWithRolesSlotProps) {
  const cat = useQuery(catalogQuery);
  const rolesQ = useQuery(rolesQuery);
  const meAccess = useQuery(myAccessQuery);
  const tree = useQuery(orgStructureRef);
  const reasons = useReasons();
  const today = todayKst();
  const [lines, setLines] = useState<DraftLine[]>(() => [blankLine(crypto.randomUUID())]);
  const [start, setStart] = useState<Start>({ when: null, date: "" });
  const [reason, setReason] = useState<Reason>({ code: null, memo: "" });
  const [tried, setTried] = useState(false);
  const [pickingKey, setPickingKey] = useState<string | null>(null);

  const roles = rolesQ.data?.items ?? [];
  // Setup (owner): an invitee's roles apply at once with no reason asked; only an operating grant picks its start and why.
  const setup = meAccess.data?.phase !== "OPERATING";
  const roots = (tree.data?.entities ?? []) as OrgNode[];

  const atomicInvite = useCommand({
    run: async (body: CreateAccessInviteBody, key: string) => {
      const preview = await previewAccessInvite(body);
      if (preview.refused > 0) throw new InviteRefused(preview);
      return createAccessInvite(body, key);
    },
    verify: createAccessInvite,
    invalidates: INVITE_WITH_ROLES_INVALIDATES,
    onSuccess: (out) => {
      onIssued({
        user_id: out.user.id,
        userId: out.user.id,
        name: personName(out.user.display_name),
        signInId: out.user.sign_in_id,
        otp: out.otp ?? "",
        expires_at: out.otp_expires_at,
        grantedCount: out.grants.length,
      });
    },
    forget: true,
  });

  const setLine = (next: DraftLine) => setLines(lines.map((x) => (x.key === next.key ? next : x)));
  const scoping = lines.find((l) => l.key === pickingKey);
  if (scoping && cat.data) {
    return (
      <ScopeSheet
        rules={rulesFor(cat.data.scope_kinds, roles.find((r) => r.id === scoping.role_id)?.lines, cat.data.domains)}
        value={scoping.scope}
        subtitle={[displayName || t("accounts.invite"), roles.find((r) => r.id === scoping.role_id)?.name_ko].filter(Boolean).join(" · ")}
        onDone={(scope) => (setLine({ ...scoping, scope }), setPickingKey(null))}
        onCancel={() => setPickingKey(null)}
      />
    );
  }

  const gaps = lines.map((l) => missing(l, lines, today));
  const refused =
    atomicInvite.error instanceof InviteRefused
      ? new Map(
          atomicInvite.error.preview.items
            .filter((i) => i.outcome === "REFUSED")
            .map((i) => [i.index, refusalText(i.refusal)]),
        )
      : new Map<number, string>();

  const grantProblems =
    gaps.some((g) => g.length > 0) ||
    (!setup && (startProblem(start, today) || reasonProblem(reason, OTHER) !== null));

  const fromDate = !setup && start.when === "DATE" ? start.date : null;
  const buildBody = (): CreateAccessInviteBody => ({
    display_name: displayName,
    employee_id: employeeId ?? null,
    sign_in_id: normalizedLogin,
    grants: lines.filter(ready).map((l) => ({
      role_id: l.role_id,
      scope: l.scope,
      ...(fromDate ? { valid_from: startToWire(fromDate) } : {}),
      valid_to: endToWire(l.end),
      effective_in_setup: setup,
    })),
    reason_code: setup ? null : reason.code,
    reason_note: setup ? null : reason.memo.trim() || null,
  });

  const submit = () => {
    setTried(true);
    onTriedAccount();
    if (accountBlockedWhy || grantProblems) {
      onFocusInvalid();
      return false;
    }
    atomicInvite.mutate(buildBody());
    return true;
  };

  const named = lines.filter(ready).map((l) =>
    t("access.grant.named", {
      role: roles.find((r) => r.id === l.role_id)?.name_ko ?? "",
      scope: scopeLabel(roots, l.scope),
      until: t("access.until", { date: l.end }),
    }),
  );

  const consequence =
    displayName === ""
      ? t("accounts.invite.consequence.pending")
      : named.length > 0
        ? t("accounts.invite.consequenceWithRoles", { name: displayName, count: named.length, grants: named.join(", ") })
        : t("access.grant.consequence.empty");

  const nonPreviewError = atomicInvite.error instanceof InviteRefused ? null : atomicInvite.error;

  return (
    <Composer
      open
      size="lg"
      title={t("accounts.invite")}
      action={{ kind: "accountInvite", mode: "assign", count: lines.length }}
      onClose={onClose}
      pending={atomicInvite.isPending}
      error={nonPreviewError}
      consequence={<><span>{consequence}</span>{cat.data && <GrantReach lines={lines} roles={roles} cat={cat.data} />}</>}
      blocked={
        accountBlockedWhy
          ? { reason: accountBlockedWhy, press: () => { setTried(true); onTriedAccount(); onFocusInvalid(); } }
          : undefined
      }
      incomplete={grantProblems}
      notice={
        refused.size > 0 ? (
          <Banner tone="danger" live="assertive">{t("access.grant.refused", { count: refused.size })}</Banner>
        ) : nonPreviewError ? (
          <>
            <CommandError error={nonPreviewError} own={ownInviteError} />
            <PasskeyError error={nonPreviewError} />
          </>
        ) : undefined
      }
      onSubmit={submit}
    >
      {accountFields}
      {rolesQ.isSuccess && roles.length === 0 && <Banner>{t("access.grant.noRoles")}</Banner>}
      <div className={accessStyles.lines} role="group" aria-labelledby="invite-grant-lines">
        <strong id="invite-grant-lines">{t("access.grant.lines")}</strong>
        {lines.map((l, i) => (
          <GrantLine
            key={l.key}
            n={i + 1}
            line={l}
            roles={roles}
            cat={cat.data}
            today={today}
            missing={tried ? gaps[i]! : []}
            refusal={refused.get(i)}
            onChange={setLine}
            onPickScope={() => setPickingKey(l.key)}
            onRemove={lines.length > 1 ? () => setLines(lines.filter((x) => x.key !== l.key)) : undefined}
          />
        ))}
        <div>
          <Button variant="ghost" onClick={() => setLines([...lines, blankLine(crypto.randomUUID())])}>
            <Plus size={16} aria-hidden /> {t("access.grant.addLine")}
          </Button>
        </div>
      </div>
      {!setup && <StartPick value={start} onChange={setStart} today={today} tried={tried} />}
      {!setup && (
        <ReasonField
          label={t("access.grant.reason")}
          codes={reasons.codes}
          other={OTHER}
          value={reason}
          onChange={setReason}
          memoMax={200}
          showErrors={tried}
        />
      )}
    </Composer>
  );
}
