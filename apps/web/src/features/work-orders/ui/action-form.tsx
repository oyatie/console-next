// SPDX-License-Identifier: LicenseRef-Proprietary
import { isDate } from "../../../ui/date/days";
import { useState } from "react";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { Composer } from "../../../ui/composer/composer";
import { Receipt } from "../../../ui/receipt/receipt";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { execute, type Outcome } from "../api/commands";
import type { Order, Plan, OptionRow, OptionKind } from "../api/queries";
import {
  emptyLine,
  val,
  positiveMoney,
  type Command,
  type Values,
  type Person,
  type Task,
  type Line,
} from "../domain/forms";
import { Picker } from "./picker";
import { fields } from "../domain/fields";
import { SimpleFields } from "./fields";
import { Secondaries, PlanItems, CostLines } from "./line-items";
type Target = { id: string; reason: string; status: string; due_at: string };
export function ActionForm({
  kind,
  order: read,
  plan,
  targets = [],
  close,
  done,
}: {
  kind: Command;
  order?: Order;
  plan?: Plan;
  targets?: Target[];
  close: () => void;
  done: (r: Outcome) => void;
}) {
  const [order] = useState(read);
  const [d, set] = useState<Values>(() => ({
    branch: order?.branch_id ?? plan?.branch_id ?? "",
    symptom: order?.symptom ?? "",
    request: order?.customer_request ?? "",
    classification: order?.maintenance_type ?? "",
    cause: order?.maintenance_cause ?? "",
    priority: order?.priority ?? "",
    primary: order?.assignments.find((x) => x.role === "PRIMARY")?.mechanic_id ?? "",
    adminApprover: order?.approval_line.find((x) => x.role === "ADMIN")?.approver_id ?? "",
    executiveApprover: order?.approval_line.find((x) => x.role === "EXECUTIVE")?.approver_id ?? "",
  }));
  const [names, label] = useState<Record<string, Person>>(() =>
    Object.fromEntries([
      ...(order?.assignments ?? []).map((a) => [a.mechanic_id, { id: a.mechanic_id, label: a.mechanic_name }]),
      ...(order?.approval_line ?? [])
        .filter((a) => a.approver_id && a.approver_name)
        .map((a) => [a.approver_id!, { id: a.approver_id!, label: a.approver_name! }]),
    ]),
  );
  const [secondary, people] = useState<Person[]>(
    (order?.assignments ?? [])
      .filter((x) => x.role === "SECONDARY")
      .map((x) => ({ id: x.mechanic_id, label: x.mechanic_name })),
  );
  const [tasks, itemize] = useState<Task[]>([]);
  const [lines, cost] = useState<Line[]>([emptyLine()]);
  const [key, recovered] = useState<string>();
  const change = (k: string, v: string) => set((x) => ({ ...x, [k]: v }));
  const choose = (k: string, row?: OptionRow) => {
    if (k === "branch") {
      set((x) => ({ ...x, branch: row?.id ?? "", asset: "", assetId: "", mechanic: "" }));
      itemize([]);
    } else if (k === "asset") {
      set((x) => ({ ...x, asset: row?.management_no ?? "", assetId: row?.id ?? "" }));
    } else change(k, row?.id ?? "");
    if (row) label((n) => ({ ...n, [row.id]: row }));
  };
  const choice = (
    k: "branch" | "asset" | "primary" | "adminApprover" | "executiveApprover" | "mechanic",
    source: OptionKind,
    optional = false,
  ) => (
    <Picker
      key={k}
      kind={source}
      label={t(`workOps.${k}`)}
      branch={k === "branch" ? "" : d.branch}
      current={names[d[k === "asset" ? "assetId" : k] ?? ""]}
      optional={optional}
      onSelect={(x) => choose(k, x)}
    />
  );
  const write = useCommand({
    run: (_: void, id: string) => execute({ kind, d, lines, tasks, secondary, order, plan }, id),
    invalidates: [
      "/api/v1/work-orders",
      "/api/work-orders",
      "/api/daily-work-plans",
      "/api/v1/settlements",
      "/api/v1/workflow-runs",
    ],
    awaitFirstRead: true,
    onSuccess: (r) => (r.key ? recovered(r.key) : done(r)),
  });
  const lat = val(d, "latitude"),
    lon = val(d, "longitude");
  const invalid =
    (kind === "reviewSettlement" && d.decision === "RETURNED" && !val(d, "comment")) ||
    fields(kind).some((f) => {
      const value = val(d, f.key);
      return value ? f.type === "date" && !isDate(value) : !f.optional;
    }) ||
    (kind === "create" && (!d.branch || !d.asset)) ||
    (kind === "assign" && (!d.primary || secondary.some((x) => x.id === d.primary))) ||
    (kind === "reviewTarget" && !d.chooseTarget) ||
    (kind === "newPlan" && (!d.branch || !d.mechanic || !tasks.length)) ||
    (kind === "newSettlement" && lines.some((l) => !l.label.trim() || !positiveMoney(l.amount))) ||
    (kind === "dispatch" &&
      (Boolean(lat) !== Boolean(lon) ||
        (!!lat && (!Number.isFinite(+lat) || Math.abs(+lat) > 90 || !Number.isFinite(+lon) || Math.abs(+lon) > 180))));
  const isPlan = ["newPlan", "sendPlan", "reviewPlan", "confirmPlan"].includes(kind);
  return (
    <Composer
      open
      title={t(`workOps.${kind}`)}
      consequence={order?.request_no ?? plan?.plan_date ?? t(isPlan ? "workOps.plan" : "workOps.order")}
      action={{
        kind: isPlan ? "dailyWorkPlan" : "fieldWorkOrder",
        mode:
          kind === "reject"
            ? "reject"
            : kind === "voidSettlement"
              ? "withdraw"
              : kind === "assign"
                ? "assign"
                : kind === "confirmPlan"
                  ? "confirm"
                  : kind === "approve" || kind === "approvePasskey"
                    ? "approve"
                    : "record",
      }}
      pending={write.isPending}
      locked={!!key}
      error={write.error}
      notice={<CommandError error={write.error} />}
      incomplete={invalid}
      onClose={close}
      onSubmit={() => write.mutate()}
    >
      {key ? (
        <Receipt state="recorded" message={t("workOps.recovered")} meta={key} />
      ) : (
        <>
          {(kind === "create" || kind === "newPlan") && choice("branch", "branch")}
          {kind === "create" && choice("asset", "asset")}
          {kind === "newPlan" && choice("mechanic", "mechanic")}
          {kind === "assign" && (
            <>
              {choice("primary", "mechanic")}
              <Secondaries branch={d.branch ?? ""} people={secondary} set={people} primary={d.primary ?? ""} />
              {choice("adminApprover", "approver", true)}
              {choice("executiveApprover", "approver", true)}
            </>
          )}
          {kind === "reviewTarget" && (
            <Field required label={t("workOps.chooseTarget")}>
              {(p) => (
                <SelectInput
                  {...p}
                  value={d.chooseTarget ?? ""}
                  onChange={(e) => change("chooseTarget", e.target.value)}
                >
                  <option value="">{t("workOps.select")}</option>
                  {targets
                    .filter((a) => a.status === "REQUESTED")
                    .map((a) => (
                      <option key={a.id} value={a.id}>
                        {fmtDateTime(a.due_at)} · {a.reason}
                      </option>
                    ))}
                </SelectInput>
              )}
            </Field>
          )}
          <SimpleFields kind={kind} d={d} change={change} />
          {kind === "newPlan" && d.branch && <PlanItems key={d.branch} branch={d.branch} tasks={tasks} set={itemize} />}
          {kind === "newSettlement" && <CostLines lines={lines} set={cost} />}
          {kind === "dispatch" && (
            <Field label={t("workOps.includeRegion")} required={false}>
              {(p) => (
                <SelectInput
                  {...p}
                  value={d.includeRegion ?? "false"}
                  onChange={(e) => change("includeRegion", e.target.value)}
                >
                  <option value="false">{t("workOps.no")}</option>
                  <option value="true">{t("workOps.yes")}</option>
                </SelectInput>
              )}
            </Field>
          )}
        </>
      )}
    </Composer>
  );
}
