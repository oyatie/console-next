// SPDX-License-Identifier: LicenseRef-Proprietary
// The places beside the list as one tree: legal entity, workplace, department and the teams under it, each with what
// choosing it lists. A place's id is the list's `unit` address (scope.ts).
import type { components } from "@console/api/schema";
import { entityName, nameKey } from "../../../reference/entity/domain/names";

type Facets = Pick<components["schemas"]["EmployeeFacets"], "legal_entity" | "workplace" | "departments">;
type Entity = components["schemas"]["LegalEntity"];
type Department = NonNullable<Facets["departments"]>[number];
/** `same`: the address of a place this one stands for as well. */
export type Place = { id: string; same?: string; name: string; count?: number; children: Place[] };

export function placeTree(entities: readonly Entity[], facets: Facets | undefined): Place[] {
  const departments = facets?.departments ?? [];
  const count = (rows: Facets["workplace"] | undefined, id: string) => rows?.find(r => r.value === id)?.count;
  const drawn = new Set<string>();
  const place = (d: Department): Place => ({ id: d.id, name: d.name, count: d.count, children: departments.filter(x => x.parent_id === d.id).map(place) });
  const tops = (at: (d: Department) => boolean) =>
    departments.filter(d => d.parent_id === null && !drawn.has(d.id) && at(d)).map(d => (drawn.add(d.id), place(d)));
  const tree = entities.map((e): Place => {
    const sites = e.workplaces.map((w): Place => ({ id: `wp:${w.id}`, name: w.current?.name ?? w.id, count: count(facets?.workplace, w.id), children: tops(d => d.workplace_id === w.id) }));
    const [only] = sites;
    // A company whose one workplace carries its name is one place to the reader.
    const same = only && sites.length === 1 && nameKey(only.name) === nameKey(entityName(e)) ? only : undefined;
    return {
      id: `le:${e.id}`,
      ...(same && { same: same.id }),
      name: entityName(e),
      count: count(facets?.legal_entity, e.id),
      children: [...(same ? same.children : sites), ...tops(d => d.legal_entity_id === e.id)],
    };
  });
  return [...tree, ...tops(() => true)];
}

export const isPlace = (p: Place, unit: string | null | undefined) => Boolean(unit) && (p.id === unit || p.same === unit);

/** The places from the top down to `unit`, itself last; empty when the tree has no such place. */
export function pathTo(tree: readonly Place[], unit: string | null | undefined): Place[] {
  for (const p of tree) {
    if (isPlace(p, unit)) return [p];
    const below = pathTo(p.children, unit);
    if (below.length) return [p, ...below];
  }
  return [];
}

const key = (s: string) => s.normalize("NFKC").replace(/\s/g, "").toLowerCase();
/** The places people type before a person's name, the closest name first. One syllable is still a surname. */
export function placesNamed(tree: readonly Place[], typed: string, limit = 3): (Place & { label: string })[] {
  const want = key(typed);
  if (want.length < 2) return [];
  const all = (places: readonly Place[], above?: string): (Place & { above?: string })[] => places.flatMap(p => [{ ...p, above }, ...all(p.children, p.name)]);
  const hits = all(tree).filter(p => key(p.name).includes(want) && (p.count ?? 0) > 0);
  hits.sort((a, b) => key(a.name).indexOf(want) - key(b.name).indexOf(want) || a.name.length - b.name.length);
  return hits.slice(0, limit).map(({ above, ...p }) => ({ ...p, label: above && hits.filter(x => x.name === p.name).length > 1 ? `${above} › ${p.name}` : p.name }));
}
