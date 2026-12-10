// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Link } from "@tanstack/react-router";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { Composer } from "../../../ui/composer/composer";
import { WizardPattern } from "../../../ui/patterns/wizard";
import { Receipt } from "../../../ui/receipt/receipt";
import { KeyValue } from "../../../ui/key-value/key-value";
import { CommandError } from "../../../lib/react/command-error";
import { useCommand } from "../../../lib/react/command";
import { confirmed } from "../api/receipt";
import { importAssets } from "../api/registry";
import { useEquipmentPermissions } from "./use-permissions";
const max = 16 * 1024 * 1024;
export function EquipmentImport() {
  const { query } = useEquipmentPermissions();
  const [file, pick] = useState<File>();
  const [confirm, review] = useState(false);
  const [report, setReport] = useState<Awaited<ReturnType<typeof importAssets>>>();
  const [recordedKey, setRecordedKey] = useState<string>();
  const valid = file && file.size > 0 && file.size <= max && /\.xlsx$/i.test(file.name);
  const upload = useCommand({
    run: (workbook: File, key: string) => confirmed(key, () => importAssets(workbook, key)),
    invalidates: ["/api/v1/equipment"],
    awaitFirstRead: true,
    onSuccess: (s) => {
      if (s.applied) setRecordedKey(s.key);
      else setReport(s.value);
      review(false);
    },
  });
  return (
    <WizardPattern
      q={query}
      head={{ title: t("equipment.import") }}
      body={
        <>
          <Field label={t("equipment.workbook")} hint={t("equipment.workbookHint")} required>
            {(p) => (
              <TextInput
                {...p}
                type="file"
                accept=".xlsx"
                onChange={(e) => {
                  pick(e.target.files?.[0]);
                  setReport(undefined);
                  setRecordedKey(undefined);
                }}
              />
            )}
          </Field>
          {file && !valid && <p role="alert">{t("equipment.workbookHint")}</p>}
          {recordedKey && <Receipt state="recorded" message={t("equipment.recovered")} meta={recordedKey} />}
          {report && (
            <>
              <Receipt state="recorded" message={t("equipment.imported", { rows: report.input_rows })} />
              <KeyValue
                items={(["added", "updated", "unchanged", "orphaned", "equipment_count"] as const).map((key) => ({
                  key,
                  label: t(`equipment.field.${key}`),
                  value: String(report[key]),
                }))}
              />
              {report.errors.length > 0 && (
                <ol>
                  {report.errors.map((e, i) => (
                    <li key={i}>
                      {e.sheet} · {e.row} · {e.message}
                    </li>
                  ))}
                </ol>
              )}
              <Link to={"/equipment" as never}>{t("equipment.register")}</Link>
            </>
          )}
        </>
      }
      actions={
        <Button disabled={!valid || !!report || !!recordedKey} onClick={() => review(true)}>
          {t("equipment.reviewUpload")}
        </Button>
      }
      overlays={
        confirm &&
        file && (
          <Composer
            open
            title={t("equipment.reviewUpload")}
            action={{ kind: "equipmentRecord", mode: "apply" }}
            onClose={() => review(false)}
            consequence={t("equipment.importEffect", { file: file.name })}
            pending={upload.isPending}
            error={upload.error}
            notice={<CommandError error={upload.error} />}
            onSubmit={() => upload.mutate(file)}
          >
            {file.name}
          </Composer>
        )
      }
    />
  );
}
