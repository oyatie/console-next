// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { saveFile } from "../../../lib/download";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { xlsxBlob } from "../../../lib/sheet-write";
import { useCan } from "../../../reference/authz/ui/use-can";
import { EXPORT_PURPOSES, keepPurpose, lastPurpose, type ExportPurpose } from "../../../reference/directory/domain/export";
import { Button, Check, Form } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Dialog } from "../../../ui/dialog";
import { ALL_MATCHING, selectionCount, type Selection } from "../../../ui/long-table/selection";
import { rosterFieldsQuery } from "../api";
import { exportRoster } from "../api/export";
import { signedInAccount } from "../api/bulk-receipt";
import type { ColumnId } from "../domain/columns";
import { columnHeading, MOST_NAMED, offeredColumns, rosterFile, screenColumns, takenQuery, type OwnColumn } from "./roster-file";
import s from "./roster.module.css";

const NONE: OwnColumn[] = [];

/**
 * The staff list as the .xlsx it is on screen: its people, order and columns, more of them for those who may see more.
 * The server logs the download, its purpose, columns and row count before the first byte. The worker register is its own
 * page under filings, opened at the workplace the list is filtered to; it is offered to those who may read it there.
 */
export function RosterExportDialog({ query, total, sel, shown, exited, close }: {
  query: { workplace_id?: string; sort?: string; as_of?: string };
  total: number;
  sel: Selection;
  /** The columns on screen. */
  shown: readonly ColumnId[];
  exited: boolean;
  close: () => void;
}) {
  const editor = useCan()("employee_directory_manage");
  const [layout, setLayout] = useState("directory");
  const navigate = useNavigate();
  const [purpose, setPurpose] = useState<ExportPurpose | null>(() => lastPurpose(signedInAccount()));
  const [tried, setTried] = useState(false);
  const ownFields = useReleaseToggle("hr-custom-fields");
  const own = useQuery({ ...rosterFieldsQuery, enabled: ownFields, retry: false }).data?.items.filter((f) => f.active) ?? NONE;
  const [changed, setPicked] = useState<readonly string[] | null>(null);
  const picked = changed ?? [...screenColumns(shown, exited), ...own.map((f) => f.id)];
  const offered = offeredColumns(editor, exited);
  const ticked = selectionCount(sel, total);
  const tooMany = (sel.kind === "ids" ? sel.ids : sel.excluded).size > MOST_NAMED;
  const [whom, setWhom] = useState(ticked && !tooMany ? "ticked" : "list");
  const [waiting, setWaiting] = useState(false);
  const run = useCommand({
    run: async () => {
      const file = rosterFile(offered.filter((c) => picked.includes(c)), own.filter((f) => picked.includes(f.id)));
      const name = t("roster.export.file", { date: todayKst() });
      setWaiting(false);
      const rows = file.rows(await exportRoster(takenQuery(query, whom === "ticked" ? sel : ALL_MATCHING), purpose!, { ...file, name }, () => setWaiting(true)));
      return { count: rows.length - 1, name, blob: await xlsxBlob(t("roster.export.directory"), rows) };
    },
    forget: true,
    onSuccess: ({ blob, name }) => {
      keepPurpose(signedInAccount(), purpose!);
      saveFile(blob, name);
      close();
    },
    announce: ({ count }) => t("roster.export.done", { count }),
  });
  const submit = () => {
    setTried(true);
    if (layout === "register") {
      close();
      void navigate({ to: "/statutory", search: { tab: "register", site: query.workplace_id } });
    } else if (purpose) run.mutate(undefined);
  };
  return (
    <Dialog open title={t("roster.export.title")} onClose={close} dismissable={!run.isPending}>
      <Form className="form" onSubmit={submit}>
        {editor && <ChoiceField label={t("roster.export.layout")} required value={layout} onChange={setLayout}
          options={[{ value: "directory", label: t("roster.export.directory") }, { value: "register", label: t("roster.head.register") }]} />}
        {layout === "directory" && <>
          {ticked > 0 && <ChoiceField label={t("roster.export.whom")} required value={whom} onChange={setWhom} options={[
            { value: "ticked", label: t("roster.export.selected", { count: ticked }), disabled: tooMany ? t("roster.export.mostNamed", { count: MOST_NAMED }) : undefined },
            { value: "list", label: t("roster.export.list", { count: total }) },
          ]} />}
          <ChoiceField
            label={t("roster.export.purpose")}
            required
            options={EXPORT_PURPOSES.map((p) => ({ value: p, label: t(`roster.export.purpose.${p}`) }))}
            value={purpose}
            onChange={(p) => setPurpose(p as ExportPurpose)}
            error={tried && !purpose ? t("roster.export.purpose.pick") : undefined}
          />
          <details>
            <summary>{t("roster.columns.title")}</summary>
            <div role="group" aria-label={t("roster.columns.title")} className={s.fileColumns}>
              {[...offered.map((id) => ({ id, label: columnHeading(id) })), ...own].map(({ id, label }) => (
                <Check key={id} checked={picked.includes(id)} onChange={() => setPicked(picked.includes(id) ? picked.filter((c) => c !== id) : [...picked, id])}><bdi>{label}</bdi></Check>
              ))}
            </div>
          </details>
          <p id="export-logged" role="status" className="muted">{t(run.isPending && waiting ? "roster.export.waiting" : "roster.export.logged")}</p>
        </>}
        <CommandError error={run.error} />
        <div className="row">
          <Button disabled={run.isPending} onClick={close}>{t("common.back")}</Button>
          <Button type="submit" variant="primary" disabled={run.isPending} aria-describedby={layout === "directory" ? "export-logged" : undefined}>{layout === "directory" ? t(whom === "ticked" ? "roster.export.ticked" : "roster.export.commit", { count: whom === "ticked" ? ticked : total }) : t("roster.export.continue")}</Button>
        </div>
      </Form>
    </Dialog>
  );
}
