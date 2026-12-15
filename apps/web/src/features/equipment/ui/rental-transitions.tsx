// SPDX-License-Identifier: LicenseRef-Proprietary
import { valueOf } from "../domain/fields";
import { t } from "@console/i18n";
import type { ActionDescription } from "../../../ui/composer/actions";
import type { InputField, Values } from "../domain/fields";
import { kstInstant } from "../domain/fields";
import {
  approvalRental,
  assessmentRental,
  completionRental,
  dispatchRental,
  handoverRental,
  inspectionsRental,
  returnRental,
  type RentalDetail,
} from "../api/rentals";
import { EquipmentCommand } from "./command-sheet";
import { options } from "../present";

import type { Transition } from "../domain/transitions";
import { LocalRefusal } from "../../../lib/refusal";
const select = (key: string, choices: readonly string[]): InputField => ({
  key,
  kind: "select",
  options: options(choices),
});
const grade = ["A", "B", "C", "D"] as const;
const dispositions = ["REDEPLOY", "REPAIR", "REFURBISH", "RESALE"] as const;
function choose<T extends string>(values: readonly T[], input: string): T {
  const selected = values.find((x) => x === input);
  if (!selected) throw new LocalRefusal(t("equipment.invalid"));
  return selected;
}
function form(
  row: RentalDetail,
  command: Transition,
): {
  fields: InputField[];
  run: (v: Values, key: string) => Promise<unknown>;
  mode: ActionDescription["mode"];
  invalid?: (v: Values) => boolean;
} {
  switch (command) {
    case "approval":
      return {
        mode: "confirm",
        fields: [select("decision", ["APPROVED", "DECLINED"]), { key: "reason", optional: true, length: 500 }],
        invalid: (v) => valueOf(v, "decision") === "DECLINED" && !v.reason?.trim(),
        run: (v, k) =>
          approvalRental(
            row.id,
            {
              decision: choose(["APPROVED", "DECLINED"] as const, valueOf(v, "decision")),
              reason: v.reason?.trim() || undefined,
            },
            k,
          ),
      };
    case "dispatch":
      return {
        mode: "record",
        fields: [
          { key: "carrierName", length: 160 },
          { key: "vehicleReference", length: 120 },
        ],
        run: (v, k) =>
          dispatchRental(
            row.id,
            { carrierName: valueOf(v, "carrierName"), vehicleReference: valueOf(v, "vehicleReference") },
            k,
          ),
      };
    case "handover":
      return {
        mode: "record",
        fields: [
          { key: "recipientName", length: 160 },
          { key: "evidenceObjectId" },
          { key: "handedOverAt", kind: "datetime-local" },
        ],
        invalid: (v) => !isUuid(v.evidenceObjectId),
        run: (v, k) =>
          handoverRental(
            row.id,
            {
              recipientName: valueOf(v, "recipientName"),
              evidenceObjectId: valueOf(v, "evidenceObjectId"),
              handedOverAt: kstInstant(valueOf(v, "handedOverAt")),
            },
            k,
          ),
      };
    case "inspections":
      return {
        mode: "record",
        fields: [
          select("outcome", ["PASS", "MAINTENANCE_PERFORMED"]),
          { key: "findings", length: 2000 },
          { key: "maintenanceNote", optional: true, length: 2000 },
        ],
        invalid: (v) => valueOf(v, "outcome") === "MAINTENANCE_PERFORMED" && !v.maintenanceNote?.trim(),
        run: (v, k) =>
          inspectionsRental(
            row.id,
            {
              outcome: choose(["PASS", "MAINTENANCE_PERFORMED"] as const, valueOf(v, "outcome")),
              findings: valueOf(v, "findings"),
              maintenanceNote: v.maintenanceNote?.trim() || undefined,
            },
            k,
          ),
      };
    case "return":
      return {
        mode: "record",
        fields: [{ key: "returnedAt", kind: "datetime-local" }],
        run: (v, k) => returnRental(row.id, { returnedAt: kstInstant(valueOf(v, "returnedAt")) }, k),
      };
    case "assessment":
      return {
        mode: "confirm",
        fields: [
          select("conditionGrade", grade),
          { key: "findings", length: 2000 },
          select("disposition", dispositions),
        ],
        run: (v, k) =>
          assessmentRental(
            row.id,
            {
              conditionGrade: choose(grade, valueOf(v, "conditionGrade")),
              findings: valueOf(v, "findings"),
              disposition: choose(dispositions, valueOf(v, "disposition")),
            },
            k,
          ),
      };
    case "completion":
      return row.assessment?.disposition === "RESALE"
        ? {
            mode: "complete",
            fields: [
              { key: "buyerName", length: 160 },
              { key: "saleAmountMinor", kind: "number", min: 1 },
            ],
            run: (v, k) =>
              completionRental(
                row.dispositionId!,
                { buyerName: valueOf(v, "buyerName"), saleAmountMinor: Number(v.saleAmountMinor) },
                k,
              ),
          }
        : {
            mode: "complete",
            fields: [{ key: "costMinor", kind: "number", min: 0 }],
            run: (v, k) => completionRental(row.dispositionId!, { costMinor: Number(v.costMinor) }, k),
          };
  }
}
const isUuid = (v?: string) => !!v && /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(v.trim());
export function RentalTransition({
  row,
  command,
  close,
  done,
}: {
  row: RentalDetail;
  command: Transition;
  close: () => void;
  done: () => void;
}) {
  const { fields, mode, run, invalid } = form(row, command);
  return (
    <EquipmentCommand
      title={t(`equipment.command.${command}`)}
      subject={row.customerName + " · " + row.siteReference}
      fields={fields}
      action={{ kind: "rentalCase", mode }}
      run={run}
      invalid={invalid}
      close={close}
      done={done}
    />
  );
}
