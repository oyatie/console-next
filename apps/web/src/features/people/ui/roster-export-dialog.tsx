// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { saveFile } from "../../../lib/download";
import { todayKst } from "../../../lib/pure/today";
import { useCan } from "../../../reference/authz/ui/use-can";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, Form } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Dialog } from "../../../ui/dialog";
import { EXPORT_PURPOSES, exportRoster, type ExportPurpose } from "../api";

/**
 * Downloads the roster as it is filtered now. The download's purpose is asked first (none preselected) and the
 * server logs it with the row count before the first byte; the dialog says so. Personal identifiers are never in
 * the file (the server exports canonical directory fields only). The worker register is its own page under filings,
 * opened at the workplace the list is filtered to; it is offered to those who may read it there.
 */
export function RosterExportDialog({ query, total, close }: { query: { workplace_id?: string }; total: number | undefined; close: () => void }) {
  const register = useCan()("employee_directory_manage");
  const [layout, setLayout] = useState<string | null>(register ? null : "directory");
  const navigate = useNavigate();
  const [purpose, setPurpose] = useState<ExportPurpose | null>(null);
  const [tried, setTried] = useState(false);
  const run = useCommand({
    run: () => exportRoster(query, purpose!),
    onSuccess: (blob) => {
      saveFile(blob, t("roster.export.file", { date: todayKst() }));
      close();
    },
    announce: () => t("roster.export.done", { count: total ?? 0 }),
  });
  const submit = () => {
    setTried(true);
    if (layout === "register") {
      close();
      void navigate({ to: "/statutory", search: { tab: "register", site: query.workplace_id } });
    } else if (layout === "directory" && purpose) run.mutate(undefined);
  };
  return (
    <Dialog open title={t("roster.export.title")} onClose={close} dismissable={!run.isPending}>
      <Form className="form" onSubmit={submit}>
        {register && <ChoiceField label={t("roster.export.layout")} required value={layout} onChange={setLayout}
          options={[{ value: "directory", label: t("roster.export.directory") }, { value: "register", label: t("roster.head.register") }]}
          error={tried && !layout ? t("roster.export.layout.pick") : undefined} />}
        {layout === "directory" && <><ChoiceField
          label={t("roster.export.purpose")}
          required
          options={EXPORT_PURPOSES.map((p) => ({ value: p, label: t(`roster.export.purpose.${p}`) }))}
          value={purpose}
          onChange={(p) => setPurpose(p as ExportPurpose)}
          error={tried && !purpose ? t("roster.export.purpose.pick") : undefined}
        />
        <p id="export-consequence" className="muted">{t("roster.export.consequence", { count: total ?? 0 })}</p>
        </>}
        <CommandError error={run.error} />
        <div className="row">
          <Button disabled={run.isPending} onClick={close}>{t("common.back")}</Button>
          <Button type="submit" variant="primary" disabled={run.isPending} aria-describedby={layout === "directory" ? "export-consequence" : undefined}>{layout === "directory" ? t("roster.export.commit", { count: total ?? 0 }) : t("roster.export.continue")}</Button>
        </div>
      </Form>
    </Dialog>
  );
}
