// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { codeLabel } from "../present";
import { valueOf } from "../domain/fields";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { QueryState } from "../../../lib/react/query-state";
import { EquipmentCommand } from "./command-sheet";
import { options } from "../present";
import { editInput, profileFields, profileValues } from "./profile-fields";
import {
  actionsQuery,
  assignSubstitute,
  decideTransfer,
  deleteAsset,
  executeAction,
  requestTransfer,
  returnSubstitute,
  rollbackAsset,
  substitutesQuery,
  transfersQuery,
  updateAsset,
  versionsQuery,
  timelineQuery,
  type Asset,
} from "../api/registry";
export type RecordAction = "edit" | "action" | "delete" | "transfer" | "decide" | "rollback" | "assign" | "release";
type Props = { row: Asset; command: RecordAction; close: () => void; done: () => void };
export function RecordCommand({ row: observed, command, close, done }: Props) {
  const [row] = useState(observed);
  const id = row.equipment_id;
  const common = { title: t(`equipment.command.${command}`), subject: row.equipment_no, close, done };
  const versions = useQuery({ ...versionsQuery(id), enabled: command === "rollback" });
  const transfers = useQuery({ ...transfersQuery(id), enabled: command === "decide" });
  const candidates = useQuery({ ...substitutesQuery(id), enabled: command === "assign" });
  const timeline = useQuery({ ...timelineQuery(id), enabled: command === "release" });
  const catalog = useQuery({ ...actionsQuery(id), enabled: command === "action" });
  const editForm = (
    <EquipmentCommand
      {...common}
      action={{ kind: "equipmentRecord", mode: "change" }}
      fields={profileFields(false)}
      initial={profileValues(row)}
      invalid={(v) => Object.keys(editInput(row, v)).length === 0}
      run={(v, k) =>
        command === "action"
          ? executeAction(id, editInput(row, v), k, row.revision ?? row.updated_at)
          : updateAsset(id, editInput(row, v), k, row.revision ?? row.updated_at)
      }
    />
  );
  switch (command) {
    case "edit":
      return editForm;
    case "action":
      return (
        <QueryState q={catalog}>
          {(data) =>
            data.actions.some((a) => a.action_id === "equipment.update_profile") ? (
              editForm
            ) : (
              <p role="status">{t("equipment.noAction")}</p>
            )
          }
        </QueryState>
      );
    case "delete":
      return (
        <EquipmentCommand
          {...common}
          danger
          action={{ kind: "equipmentRecord", mode: "remove" }}
          fields={[]}
          run={(_, k) => deleteAsset(id, k, row.revision ?? row.updated_at)}
        />
      );
    case "transfer":
      return (
        <EquipmentCommand
          {...common}
          action={{ kind: "equipmentRecord", mode: "request" }}
          fields={[{ key: "to_owner" }, { key: "reason", length: 1000 }]}
          run={(v, k) => requestTransfer(id, { to_owner: valueOf(v, "to_owner"), reason: valueOf(v, "reason") }, k)}
        />
      );
    case "decide":
      return (
        <QueryState q={transfers}>
          {(r) => (
            <EquipmentCommand
              {...common}
              action={{ kind: "equipmentRecord", mode: "confirm" }}
              fields={[
                {
                  key: "transfer",
                  kind: "select",
                  options: r.items
                    .filter((x) => x.status === "PENDING")
                    .map((x) => ({ value: x.id, label: x.to_owner + " · " + codeLabel(x.current_step) })),
                },
                { key: "decision", kind: "select", options: options(["approve", "reject"]) },
                { key: "comment", length: 1000 },
              ]}
              run={(v, k) =>
                decideTransfer(
                  valueOf(v, "transfer"),
                  {
                    decision: valueOf(v, "decision") === "approve" ? "approve" : "reject",
                    comment: valueOf(v, "comment"),
                  },
                  k,
                )
              }
            />
          )}
        </QueryState>
      );
    case "rollback":
      return (
        <QueryState q={versions}>
          {(r) => (
            <EquipmentCommand
              {...common}
              danger
              action={{ kind: "equipmentRecord", mode: "apply" }}
              fields={[
                {
                  key: "version",
                  kind: "select",
                  options: r.items
                    .filter((x) => x.version !== Math.max(...r.items.map((a) => a.version)))
                    .map((x) => ({ value: String(x.version), label: x.version + " · " + fmtDateTime(x.createdAt) })),
                },
              ]}
              run={(v, k) => rollbackAsset(id, Number(v.version), k, row.revision ?? row.updated_at)}
            />
          )}
        </QueryState>
      );
    case "assign":
      return (
        <QueryState q={candidates}>
          {(r) => (
            <EquipmentCommand
              {...common}
              action={{ kind: "equipmentRecord", mode: "assign" }}
              fields={[
                {
                  key: "substitute",
                  kind: "select",
                  options: r.items.map((x) => ({
                    value: x.equipment_id,
                    label: x.equipment_no + " · " + x.ton_text + " · " + x.site_name,
                  })),
                },
                { key: "assignment_location" },
              ]}
              run={(v, k) =>
                assignSubstitute(
                  {
                    source_equipment_id: id,
                    substitute_equipment_id: valueOf(v, "substitute"),
                    assignment_location: valueOf(v, "assignment_location"),
                  },
                  k,
                )
              }
            />
          )}
        </QueryState>
      );
    case "release":
      return (
        <QueryState q={timeline}>
          {(r) => (
            <EquipmentCommand
              {...common}
              action={{ kind: "equipmentRecord", mode: "complete" }}
              fields={[
                {
                  key: "assignment",
                  kind: "select",
                  options: (r.active_substitutions ?? []).map((x) => ({
                    value: x.id,
                    label: x.assignment_location + " · " + fmtDateTime(x.assigned_at),
                  })),
                },
                { key: "return_note", optional: true },
              ]}
              run={(v, k) =>
                returnSubstitute(valueOf(v, "assignment"), { return_note: v.return_note?.trim() || undefined }, k)
              }
            />
          )}
        </QueryState>
      );
  }
}
