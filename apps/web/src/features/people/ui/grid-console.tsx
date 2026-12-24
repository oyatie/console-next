// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { X } from "lucide-react";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import type { ReadState } from "../../../lib/react/query-view";
import { modHint } from "../../../lib/mod-hint";
import { editable } from "../../../lib/editable";
import { matches } from "../../../lib/pure/keys";
import { Button, IconButton } from "../../../ui/button/button";
import { Kbd } from "../../../ui/kbd/kbd";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { WizardPattern } from "../../../ui/patterns/wizard";
import { StepLine } from "../../../ui/step-line/step-line";

type Step = { key: string; label: string; state: "done" | "current" | "waiting" };

export function GridConsole({
  q,
  scope,
  steps,
  step,
  body,
  errors,
  emptied,
  held,
  changedPeople,
  nowCells,
  secondCells,
  previewCounts,
  checkPending,
  commitPending,
  hasRowsToCheck,
  error,
  onFirstError,
  onUndo,
  onRedo,
  onCheck,
  onBack,
  onCommit,
  onClose,
}: {
  q: ReadState;
  scope: string;
  steps: readonly Step[];
  step: "edit" | "check" | "done";
  body: ReactNode;
  errors: number;
  /** Cells that would be left empty, of those counted. */
  emptied: number;
  /** Pasted rows still waiting for someone to say who they are about. */
  held: number;
  changedPeople: number;
  nowCells: number;
  secondCells: number;
  previewCounts: { people: number; cells: number; refused: number } | null;
  checkPending: boolean;
  commitPending: boolean;
  hasRowsToCheck: boolean;
  error: unknown;
  onFirstError: () => void;
  /** Undo and redo while editing, when there is anything to. */
  onUndo?: () => void;
  onRedo?: () => void;
  onCheck: () => void;
  onBack: () => void;
  onCommit: () => void;
  onClose: () => void;
}) {
  const bodyRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const undo = matches(e, "Mod+z"), redo = matches(e, "Mod+Shift+z") || matches(e, "Mod+y");
      // Text being typed undoes its own letters; the input a grid keeps ready in its active cell holds none.
      const typing = editable(e.target) && !(e.target as Element).closest("[role=gridcell]:not([data-editing])");
      if ((undo || redo) && step === "edit" && !typing) return (e.preventDefault(), (undo ? onUndo : onRedo)?.());
      if (e.key !== "Enter" || e.shiftKey || !(e.metaKey || e.ctrlKey) || e.isComposing || e.keyCode === 229) return;
      if (step === "done") return;
      e.preventDefault();
      if (step === "edit" && hasRowsToCheck) onCheck();
      if (step === "check") onCommit();
    };
    const node = bodyRef.current;
    node?.addEventListener("keydown", onKey);
    return () => node?.removeEventListener("keydown", onKey);
  }, [step, hasRowsToCheck, onCheck, onCommit, onUndo, onRedo]);

  return (
    <WizardPattern
      q={q}
      back={{ to: "/people", label: t("people.title") }}
      head={{
        title: t("bulkGrid.crumb"), recordTitle: t("bulkGrid.title", { scope }),
        crumbs: <Crumbs items={[<Link key="people" to="/people" search={{}}>{t("people.title")}</Link>]} current={t("bulkGrid.crumb")} />,
        actions: (
          <IconButton label={t("bulk.page.close")} onClick={onClose}>
            <X size={16} aria-hidden />
          </IconButton>
        ),
      }}
      steps={<StepLine steps={[...steps]} label={t("bulk.page.steps")} />}
      body={<div ref={bodyRef} data-sheet-grid-step={step === "edit" || undefined}>{body}</div>}
      notice={
        step !== "done" ? (
          <CommandError
            error={error}
            own={(code) => (code === "rows_changed_since_preview" ? t("bulkGrid.changedMeanwhile") : undefined)}
          />
        ) : undefined
      }
      consequence={
        step === "done"
          ? undefined
          : <b>{[
              step === "check" && previewCounts
                ? t(previewCounts.refused ? "bulkGrid.preview.foot" : "bulkGrid.preview.footClean", { ...previewCounts, n: previewCounts.people })
                : t("bulkGrid.foot", { n: changedPeople, now: nowCells, second: secondCells, errors }),
              emptied > 0 && t("bulkGrid.emptied", { n: emptied }),
              held > 0 && t("bulkGrid.paste.held", { n: held }),
            ].filter(Boolean).join(" · ")}</b>
      }
      actions={
        step === "done" ? null : step === "edit" ? (
          <>
            {errors > 0 && (
              <Button onClick={onFirstError}>
                {t("bulkGrid.firstError")}
                <Kbd keys="F8" />
              </Button>
            )}
            <Button variant="primary" aria-disabled={checkPending || !hasRowsToCheck || undefined} onClick={() => hasRowsToCheck && onCheck()}>
              {errors ? t("bulkGrid.toCheck", { n: errors }) : t("bulkGrid.toCheckClean")}
              <Kbd keys={modHint("↵")} />
            </Button>
          </>
        ) : previewCounts ? (
          <>
            <Button variant="ghost" aria-disabled={commitPending || undefined} onClick={() => commitPending || onBack()}>
              {t("bulkGrid.back")}
            </Button>
            <Button variant="primary" aria-disabled={commitPending || undefined} onClick={onCommit}>
              {[t("bulkGrid.commit", { n: previewCounts.people, cells: previewCounts.cells }), emptied > 0 && t("bulkGrid.emptied", { n: emptied })].filter(Boolean).join(" · ")}
              <Kbd keys={modHint("↵")} />
            </Button>
          </>
        ) : null
      }
      statusSegments={[
        { id: "scope", tone: "strong", content: t("bulkGrid.crumb") },
        { id: "step", content: steps.find((x) => x.key === step)?.label ?? t("bulkGrid.crumb") },
      ]}
    />
  );
}
