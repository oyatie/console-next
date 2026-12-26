// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { focusIfLost } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { queryView, readGroup } from "../../../lib/react/query-view";
import { entitiesRef } from "../../../reference/entity/api";
import { rulesQuery } from "../../../reference/identifiers/api";
import { excludeReasonsQuery, preview as upload } from "../api";
import type { ImportDryRun, ImportPreview, ImportReport } from "../domain/contract";
import { keptJob } from "../domain/job";
import { mappingJson, type Mapping } from "../domain/mapping";
import type { Sheet } from "../domain/sheet-entry";
import { initialPicks, type Picks } from "../domain/steps";
import { clearSheetDraft } from "./use-sheet-draft";
import type { Source } from "./upload-step";

const route = getRouteApi("/app/people/import");
export const IMPORT_STEPS = ["upload", "preview", "dryrun", "done"] as const;
const AT = { upload: 0, preview: 1, dryrun: 2, job: 2, done: 3 } as const;
const HEADING = { upload: "import-title", preview: "import-sheets", dryrun: "import-dry", job: "import-job", done: "import-done" } as const;

export function useImportWorkspace() {
  const entities = useQuery(entitiesRef);
  const numbers = useQuery(rulesQuery);
  const reasons = useQuery(excludeReasonsQuery);
  const reads = [entities, numbers, reasons];
  const references = readGroup(reads);
  // The guide is drawn with the first thing the step says, on a phone below it, and stays when that is asked again.
  const [guided, setGuided] = useState(false);
  if (!guided && queryView(references) !== "loading") setGuided(true);
  const failed = reads.findIndex((q) => q.error === references.error && q.error != null);
  const labels = [t("importReference.entities"), t("importReference.numbers"), t("importReference.reasons")];
  const { mode, run } = route.useSearch();
  const [source, setSource] = useState<Source | null>(null);
  const [mapping, setMapping] = useState<Mapping>({});
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [picks, setPicks] = useState<Picks | null>(null);
  // A check belongs to the reading it was made for: one that ends after another file was chosen is never shown under it.
  const [checked, setDry] = useState<ImportDryRun | null>(null);
  const dry = checked?.run_id === preview?.run_id ? checked : null;
  // What the server is still asked about the page on screen ends when the user leaves it, for its columns or another file.
  const [asking, setAsking] = useState(() => new AbortController());
  const leave = () => (asking.abort(), setAsking(new AbortController()));
  const [report, setReport] = useState<ImportReport | null>(null);
  // A kept job re-attaches here: with no run in the address, or with its own run there after a reload, so its finish
  // is handled as on the screen that started it (a sheet's draft goes with it).
  const [jobRun, setJobRun] = useState<string | null>(() => {
    const kept = keptJob()?.runId ?? null;
    return !run || run === kept ? kept : null;
  });
  const [expired, setExpired] = useState(false);
  // The web sheet's rows live here, not in the sheet: the preview and dry run replace it on screen, and going back
  // must find every row as typed, registration numbers included (those are never written to the draft).
  const [sheet, setSheet] = useState<Sheet | null>(null);
  // The sent file's row the dry run was on when it went back: the sheet opens on that person.
  const [land, setLand] = useState<number>();
  // The address names the run on screen: the followed job while it is that job's run (or names none yet), else that run.
  const following = jobRun !== null && (!run || run === jobRun);
  const step = report ? "done" : following ? "job" : run ? "done" : dry ? "dryrun" : preview ? "preview" : "upload";
  const first = useRef(true);
  useEffect(() => {
    if (first.current) first.current = false;
    else focusIfLost(HEADING[step]);
  }, [step]);

  const onRead = (p: ImportPreview) => (setPreview(p), setDry(null), setExpired(false));
  const reread = useCommand({
    run: (m: Mapping) => upload(source!.file, source!.start, source!.end, mappingJson(m), asking.signal),
    onSuccess: (p: ImportPreview, m) => {
      if (asking.signal.aborted) return;
      setMapping(m);
      onRead(p);
    },
  });
  // Days and hours worked belong to one pay period: the file is read again with the period chosen for it.
  const reperiod = useCommand({
    run: (period: { start: string; end: string }) => upload(source!.file, period.start, period.end, mappingJson(mapping), asking.signal),
    onSuccess: (p: ImportPreview, period) => {
      if (asking.signal.aborted) return;
      setSource((s) => s && { ...s, ...period });
      onRead(p);
    },
  });
  const forgetReading = () => (reread.reset(), reperiod.reset());
  const restart = (row?: number) => (leave(), setLand(row), setSource(null), setMapping({}), setPreview(null), setPicks(null), setDry(null), setExpired(false), forgetReading());
  const toSheets = () => (leave(), setDry(null));
  const navigate = useNavigate();
  const onApplied = useCallback((r: ImportReport) => {
    setReport(r);
    // The people typed into the sheet are in: the sheet is done with, its draft too. A file's apply leaves both.
    if (mode === "sheet") {
      clearSheetDraft();
      setSheet(null);
    }
    void navigate({ to: "/people/import", search: { run: jobRun ?? preview!.run_id }, replace: true });
  }, [navigate, jobRun, preview, mode]);
  // The followed job's run is in the address before its progress is drawn: a reload then reads the run from the
  // server, whatever this browser kept or cleared meanwhile.
  useLayoutEffect(() => {
    if (jobRun && !run) void navigate({ to: "/people/import", search: { mode, run: jobRun }, replace: true });
  }, [jobRun, run, mode, navigate]);
  const onJobFailed = useCallback(() => {
    setJobRun(null);
    void navigate({ to: "/people/import", search: { mode }, replace: true });
  }, [mode, navigate]);
  // A sheet's upload comes with the mapping it was read by, so reading the same file again binds the same columns.
  const startPreview = (p: ImportPreview, file: Source, m: Mapping = {}) => (setSource(file), setMapping(m), setPreview(p), setPicks(initialPicks()));
  const setMode = (m?: "sheet" | "paste") => void navigate({ to: "/people/import", search: m ? { mode: m } : {}, replace: true });

  return {
    references,
    guided,
    failedName: labels[failed] ?? "",
    mode,
    run,
    source,
    mapping,
    setMapping,
    preview,
    picks,
    setPicks,
    dry,
    // A page that was left keeps the signal it had: its late answer takes nobody's place.
    setDry: (d: ImportDryRun) => {
      if (!asking.signal.aborted) setDry(d);
    },
    signal: asking.signal,
    report,
    jobRun,
    setJobRun,
    expired,
    setExpired,
    step,
    at: AT[step],
    reread,
    reperiod,
    forgetReading,
    restart,
    toSheets,
    onApplied,
    onJobFailed,
    startPreview,
    sheet,
    setSheet,
    land,
    setMode,
    closeWorkspace: () => void navigate({ to: "/people", search: {} }),
  };
}
