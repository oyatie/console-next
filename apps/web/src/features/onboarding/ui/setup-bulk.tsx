import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { saveFile } from "../../../lib/download";
import { Button } from "../../../ui/button/button";
import { entitiesRef, orgStructureRef, kindsRef } from "../../../reference/entity/api";
import { SHEET_COLUMNS, setupSheet } from "../domain/sheet";

/** The org sheet, with its columns even before the first entity: offered once the structure, entities and kinds are read. */
export function SheetDownload() {
  const q = useQuery(orgStructureRef);
  const entities = useQuery(entitiesRef);
  const kinds = useQuery(kindsRef);
  const download = () => {
    const csv = setupSheet(q.data!, entities.data!.items, SHEET_COLUMNS.map((key) => t(`structureChart.sheet.${key}`)), (node) => {
      const key = node.kind === "LEGAL_ENTITY" ? "entity" : node.kind === "DEPARTMENT" ? "dept" : "site";
      const kind = kinds.data?.items.find((k) => k.code === node.workplace_kind)?.label;
      const name = t(`structure.level.${key}`);
      return kind && kind !== name ? `${name} · ${kind}` : name;
    });
    saveFile(new Blob([csv], { type: "text/csv;charset=utf-8" }), t("structureChart.sheet.file", { date: todayKst() }));
  };
  // A sheet that cannot be built is not offered; the screens it summarises say what failed. A re-read that fails while
  // the last answer stands keeps the button, so a passing outage never moves the page head.
  if ((q.isError && !q.data) || (entities.isError && !entities.data) || (kinds.isError && !kinds.data)) return null;
  return <Button size="sm" disabled={!q.data || !entities.data || !kinds.data} onClick={download}>{t("setup.bulk.download")}</Button>;
}
