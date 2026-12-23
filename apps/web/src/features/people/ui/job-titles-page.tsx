import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { JOB_TITLE_KIND, JOB_TITLE_STATUS, label as enumLabel } from "../../../lib/labels";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { SettingsViewsNav } from "../../../shell/settings-nav";
import { useSettingsViews } from "../../../shell/use-settings-views";
import { Button, Form } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { EmptyState } from "../../../ui/empty-state";
import { EnumValue } from "../../../ui/enum-value";
import { Field, TextInput } from "../../../ui/field/field";
import { StatRow } from "../../../ui/key-value/key-value";
import { typedWhole } from "../../../ui/number-field/number-format";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { FormSection } from "../../../ui/patterns/form-section";
import { SettingsPattern } from "../../../ui/patterns/settings";
import { Table, type Column } from "../../../ui/table";
import { addJobTitle, jobTitleSchemas, jobTitlesQuery, updateJobTitle, type JobTitleKind } from "../api";
import { RANKED_KINDS, titleSuggestions, type JobTitle } from "../domain/titles";
import { JobTitleEdit } from "./job-title-edit";
import sf from "./settings-form.module.css";

const rules = jobTitleSchemas.create.properties;

/**
 * The company's position catalog (BW-13): every title, most senior first, the ones no longer used kept for history.
 * Promotions pick from the active ones and the rank decides a demotion. Who may change the list is the server's
 * (job_title_manage); without it the list is read-only and says who keeps it.
 */
export function JobTitlesPage() {
  const titles = useQuery(jobTitlesQuery);
  const navItems = useSettingsViews();
  const [editingId, setEditingId] = useState<string | null>(null);
  // Who may change the lists is the server's verdict on this user (Cedar job_title_manage, BE-EMP-UI §1).
  const manage = titles.data?.can_manage === true;
  // One list per kind, each named for its kind: a grade is never called a title.
  const columns = (kind: JobTitleKind): Column<JobTitle>[] => [
    { header: t("titles.col.labelOf", { kind: kindName(kind) }), cell: (x) => <bdi className={sf.wrap}>{x.label}</bdi>, card: "title", width: "summary" },
    { header: t("titles.col.rank"), cell: (x) => (x.grade_rank === null ? t("titles.unranked") : <span className="num">{x.grade_rank}</span>), width: "code" },
    { header: t("titles.col.state"), cell: (x) => <EnumValue e={JOB_TITLE_STATUS} value={x.active ? "active" : "inactive"} />, width: "status" },
    ...(manage ? [{ header: t("titles.col.actions"), cell: (x: JobTitle) => <Toggle x={x} onEdit={(entry) => setEditingId(entry.id)} />, card: "action" as const }] : []),
  ];
  const editingEntry = titles.data?.items.find((x) => x.id === editingId) ?? null;
  const items = titles.data?.items ?? [];

  return (
    <SettingsPattern
      q={titles}
      head={{
        title: t("titles.title"),
        tools: <Link to="/people" search={{}} className={buttonClass("secondary", { size: "sm" })}>{t("people.title")}</Link>,
      }}
      views={navItems.length > 0 ? <SettingsViewsNav items={navItems} current="/people/job-titles" /> : undefined}
      summary={
        titles.data ? (
          <StatRow
            label={t("titles.title")}
            items={JOB_TITLE_KIND.values.map((kind) => ({ key: kind, label: kindName(kind), value: fmtNumber(items.filter((x) => x.kind === kind).length) }))}
          />
        ) : undefined
      }
      panel={
        titles.data ? (
          <>
            <AddTitle manage={manage} />
            {JOB_TITLE_KIND.values.map((kind) => {
              const rows = items.filter((x) => x.kind === kind);
              const offer = manage ? titleSuggestions(kind, rows, (key) => t(`titles.suggest.${key}`)) : [];
              if (!rows.length && !offer.length) return null;
              return (
                <section key={kind} aria-labelledby={`titles-${kind}`}>
                  <PaneHead titleId={`titles-${kind}`} title={kindName(kind)} meta={fmtNumber(rows.length)} level={2} actions={offer.length > 1 ? <AcceptSuggestions kind={kind} offer={offer} /> : undefined} />
                  {rows.length > 0 && <Table scrollLayout="auto" mobileLayout="cards" label={kindName(kind)} rows={rows} rowId={(x) => x.id} columns={columns(kind)} />}
                  {offer.length > 0 && <FormSection><Suggestions kind={kind} offer={offer} /></FormSection>}
                </section>
              );
            })}
            {!items.length && !manage && (
              <FormSection>
                <EmptyState title={t("titles.none.title")} reason={t("titles.none.read")} />
              </FormSection>
            )}
          </>
        ) : null
      }
      record={
        manage && editingEntry
          ? {
              id: `edit-${editingEntry.id}`,
              label: t("titles.edit.title", { label: editingEntry.label }),
              title: t("titles.edit.title", { label: editingEntry.label }),
              onClose: () => setEditingId(null),
              returnFocus: () => document.getElementById(`jt-edit-${editingEntry.id}`),
              children: <FormSection><JobTitleEdit key={editingEntry.id} entry={editingEntry} onClose={() => setEditingId(null)} /></FormSection>,
            }
          : undefined
      }
      statusSegments={
        titles.data
          ? [
              { id: "scope", tone: "strong", content: t("titles.title") },
              { id: "count", content: fmtNumber(titles.data.items.length) },
            ]
          : undefined
      }
    />
  );
}

const kindName = (kind: JobTitleKind) => enumLabel(JOB_TITLE_KIND, kind);
type Offer = ReturnType<typeof titleSuggestions>;

/** Adds suggested entries as offered (their words and junior-first ranks), one request each; a repeat adds only what is still open. */
function useAccept(kind: JobTitleKind) {
  return useCommand({
    run: async (offer: Offer) => {
      for (const x of offer) await addJobTitle({ kind, label: x.label, grade_rank: x.grade_rank });
    },
    invalidates: ["/api/v1/job-titles"],
    settle: true,
  });
}

/** A list's suggestions, each accepted by one click and editable afterwards like any entry. */
function Suggestions({ kind, offer }: { kind: JobTitleKind; offer: Offer }) {
  const run = useAccept(kind);
  return (
    <>
      <div role="group" aria-label={t("titles.suggest.group", { kind: kindName(kind) })} className="row">
        {offer.map((x) => (
          <Button key={x.label} size="sm" variant="secondary" aria-label={t("titles.suggest.one", { label: x.label })} aria-disabled={run.isPending || undefined} onClick={() => run.mutate([x])}>
            {x.label}
          </Button>
        ))}
      </div>
      <CommandError error={run.error} />
    </>
  );
}

/** Every open suggestion of a list in one click. */
function AcceptSuggestions({ kind, offer }: { kind: JobTitleKind; offer: Offer }) {
  const run = useAccept(kind);
  return (
    <>
      <Button size="sm" variant="primary" aria-label={t("titles.suggest.allLabel", { count: offer.length, kind: kindName(kind) })} aria-disabled={run.isPending || undefined} onClick={() => run.mutate(offer)}>
        {t("titles.suggest.all", { count: offer.length })}
      </Button>
      <CommandError error={run.error} />
    </>
  );
}

/**
 * A new entry on one of the five lists, chosen first (nothing preselected), and its optional rank (higher is more
 * senior); adding a label the list already has is harmless.
 */
function AddTitle({ manage }: { manage: boolean }) {
  const [kind, setKind] = useState<JobTitleKind | null>(null);
  const [label, setLabel] = useState("");
  const [rank, setRank] = useState("");
  const [tried, setTried] = useState(false);
  const ranked = kind !== null && RANKED_KINDS.includes(kind);
  const n = rank === "" || !ranked ? null : Number(rank);
  const bad = n !== null && (!Number.isInteger(n) || n < rules.grade_rank.minimum || n > rules.grade_rank.maximum);
  const run = useCommand({
    run: () => addJobTitle({ kind: kind!, label: label.trim(), grade_rank: n }),
    invalidates: ["/api/v1/job-titles"],
    // The added row and the status land together, so the list never shifts under the next click.
    settle: true,
    onSuccess: () => (setLabel(""), setRank(""), setTried(false)),
  });
  const form = manage ? (
    <Form
      className={`form ${sf.narrowFields}`}
      aria-labelledby="titles-add"
      noValidate
      onSubmit={() => {
        setTried(true);
        if (kind && label.trim() && !bad) run.mutate(undefined);
      }}
    >
      <ChoiceField
        label={t("titles.col.kind")}
        required
        options={JOB_TITLE_KIND.values.map((v) => ({ value: v, label: enumLabel(JOB_TITLE_KIND, v) }))}
        value={kind}
        onChange={(v) => (run.reset(), setKind(v as JobTitleKind))}
        error={tried && !kind ? t("titles.kind.missing") : undefined}
      />
      <div className="grid-3">
        <Field label={kind ? t("titles.col.labelOf", { kind: kindName(kind) }) : t("titles.col.label")} required error={tried && !label.trim() ? t("titles.label.missing") : undefined}>
          {(p) => <TextInput {...p} value={label} maxLength={rules.label.maxLength} onChange={(e) => (run.reset(), setLabel(e.target.value))} />}
        </Field>
        {ranked && <Field label={t("titles.col.rank")} required={false} hint={t("titles.rank.hint", { min: rules.grade_rank.minimum, max: rules.grade_rank.maximum })} error={bad ? t("titles.rank.bad", { min: rules.grade_rank.minimum, max: rules.grade_rank.maximum }) : undefined}>
          {(p) => <TextInput {...p} className="num" inputMode="numeric" value={rank} onChange={(e) => setRank(typedWhole(e.target.value, rank))} />}
        </Field>}
      </div>
      <CommandError error={run.error} />
      <div className="form__actions">
        <Button type="submit" variant="primary" aria-disabled={run.isPending || undefined}>{t("titles.add.commit")}</Button>
      </div>
    </Form>
  ) : null;
  const statusNode = (run.isSuccess || !manage) ? (
    <p role="status">{manage ? t(run.data?.active ? "titles.added" : "people.title.inactive", { label: run.data?.label ?? "" }) : t("empFix.catalog.denied", { field: t("titles.list") })}</p>
  ) : null;

  return (
    <>
      {statusNode ? <FormSection>{statusNode}</FormSection> : null}
      {form ? (
        <section aria-labelledby="titles-add">
          <PaneHead titleId="titles-add" title={t("titles.add")} level={2} />
          <FormSection>{form}</FormSection>
        </section>
      ) : null}
    </>
  );
}

/** Stops or resumes offering a title to new promotions; history and scheduled promotions keep resolving it. */
function Toggle({ x, onEdit }: { x: JobTitle; onEdit: (x: JobTitle) => void }) {
  const run = useCommand({ run: () => updateJobTitle(x.id, { active: !x.active }), invalidates: ["/api/v1/job-titles"], settle: true });
  const toggleKey = x.active ? "deactivate" : "activate";
  return (
    <>
      <Button
        id={`jt-edit-${x.id}`}
        size="sm"
        variant="ghost"
        aria-label={t("titles.edit", { label: x.label })}
        onClick={() => onEdit(x)}
      >
        {t("titles.action.edit")}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        aria-label={t(`titles.${toggleKey}`, { label: x.label })}
        onClick={() => run.mutate(undefined)}
        aria-disabled={run.isPending || undefined}
      >
        {t(`titles.action.${toggleKey}`)}
      </Button>
      <CommandError error={run.error} />
    </>
  );
}
