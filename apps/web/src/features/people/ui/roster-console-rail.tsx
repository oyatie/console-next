// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type Dispatch, type SetStateAction } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { FilterRail, type FilterRailTreeNode } from "../../../ui/filter-rail/filter-rail";
import { isPlace, pathTo, type Place } from "../domain/places";
import type { Review, StatusView } from "../domain/roster";
import { EMPLOYMENT_TYPES } from "../domain/register";
import type { EmpType } from "./roster-console-data";

type EmployeeFacets = components["schemas"]["EmployeeFacets"];

export function RosterConsoleRail({
  places,
  facets,
  unit,
  idsActive = false,
  empTypes,
  setEmpTypes,
  review,
  inProbation = false,
  addressMissing = false,
  registerMissingCount,
  addressMissingCount = 0,
  probationCount = 0,
  soonDays,
  contractSoonCount,
  activeFilterCount,
  q,
  status,
  setFilter,
  resetAll,
  phoneTools,
}: {
  /** Undefined until the entities and the counts have answered: the rail's sections wait for them, so the affiliation tree
   * heading them never lands, or grows, above sections already drawn. */
  places: readonly Place[] | undefined;
  facets: EmployeeFacets | undefined;
  unit: string | null | undefined;
  idsActive?: boolean;
  empTypes: ReadonlySet<EmpType>;
  setEmpTypes: Dispatch<SetStateAction<Set<EmpType>>>;
  review: readonly Review[];
  inProbation?: boolean;
  addressMissing?: boolean;
  registerMissingCount: number;
  addressMissingCount?: number;
  probationCount?: number;
  soonDays: number | undefined;
  contractSoonCount: number;
  activeFilterCount: number;
  q: string;
  status: StatusView;
  setFilter: (patch: { unit?: string | null; review?: Review[]; inProbation?: boolean; addressMissing?: boolean }) => void;
  resetAll: () => void;
  phoneTools?: React.ReactNode;
}) {
  const empTypeCountMap = new Map((facets?.employment_type ?? []).map(x => [x.value, x.count]));
  // What the reader opened or closed; until then a branch is open when it leads to the chosen place, comes first or stands alone.
  const [opened, setOpened] = useState<ReadonlyMap<string, boolean>>(() => new Map());
  const toChosen = pathTo(places ?? [], unit).slice(0, -1);
  const nodes = (level: readonly Place[], top = false): FilterRailTreeNode[] => level.map((p, index) => {
    const expanded = opened.get(p.id) ?? (toChosen.includes(p) || level.length === 1 || (top && index === 0));
    return {
      id: p.id,
      label: p.name,
      checked: isPlace(p, unit),
      count: p.count === undefined ? undefined : fmtNumber(p.count),
      expanded,
      expandLabel: t(expanded ? "people.rail.collapse" : "people.rail.expand", { name: p.name }),
      onToggleExpand: () => setOpened(now => new Map(now).set(p.id, !expanded)),
      onChange: checked => setFilter({ unit: checked ? p.id : null }),
      children: nodes(p.children),
    };
  });

  return (
    <FilterRail
      label={t("people.filter.label")}
      toggleLabel={t("people.rail.toggle")}
      activeCount={activeFilterCount}
      phoneTools={phoneTools}
      org={
        places && places.length > 0
          ? {
              title: t("people.rail.org"),
              all: {
                label: t("people.rail.allEntities"),
                checked: !unit,
                onChange: checked => {
                  if (checked) setFilter({ unit: null });
                },
              },
              nodes: nodes(places, true),
            }
          : undefined
      }
      groups={places && [
        {
          id: "empType",
          title: t("people.rail.empType"),
          items: EMPLOYMENT_TYPES.map(code => {
            const count = empTypeCountMap.get(code);
            return {
              id: code,
              label: label(EMPLOYMENT_TYPE, code),
              checked: empTypes.has(code),
              count: count && count > 0 ? fmtNumber(count) : undefined,
              onChange: checked =>
                setEmpTypes(prev => {
                  const next = new Set(prev);
                  if (checked) next.add(code);
                  else next.delete(code);
                  return next;
                }),
            };
          }),
        },
        {
          id: "missing",
          title: t("people.rail.missing"),
          items: [
            {
              id: "missingAny",
              label: t("people.rail.missingAny"),
              checked: review.includes("register"),
              count: registerMissingCount > 0 ? fmtNumber(registerMissingCount) : undefined,
              onChange: checked =>
                setFilter({
                  review: checked ? [...review.filter(x => x !== "register"), "register"] : review.filter(x => x !== "register"),
                }),
            },
            {
              id: "addressMissing",
              label: t("people.rail.addressMissing"),
              checked: addressMissing,
              count: addressMissingCount > 0 ? fmtNumber(addressMissingCount) : undefined,
              onChange: checked => setFilter({ addressMissing: checked }),
            },
          ],
        },
        {
          id: "upcoming",
          title: t("people.rail.upcoming"),
          items: [
            {
              id: "probation",
              label: t("people.rail.inProbation"),
              checked: inProbation,
              count: probationCount > 0 ? fmtNumber(probationCount) : undefined,
              onChange: checked => setFilter({ inProbation: checked }),
            },
            ...(soonDays !== undefined
              ? [
                  {
                    id: "contract",
                    label: t("people.rail.contractEnding"),
                    checked: review.includes("contractSoon"),
                    count: contractSoonCount > 0 ? fmtNumber(contractSoonCount) : undefined,
                    onChange: (checked: boolean) =>
                      setFilter({
                        review: checked
                          ? [...review.filter(x => x !== "contractSoon" && x !== "contractPast"), "contractSoon"]
                          : review.filter(x => x !== "contractSoon"),
                      }),
                  },
                ]
              : []),
          ],
        },
      ]}
      reset={{
        label: t("people.rail.clear"),
        disabled: activeFilterCount === 0 && !idsActive && !q && status === "current",
        onReset: resetAll,
      }}
    />
  );
}
