import { createElement } from "react";
import { ReadSkeleton } from "../ui/skeleton/skeleton";
import { readRequirement } from "./route-reads";
import { TABS, type Tab } from "../features/entity/domain/tabs";
import { createRoute, lazyRouteComponent, redirect } from "@tanstack/react-router";
import { app, flag, screen, str } from "./app";

const load = () => import("../features/entity/ui/entity-routes");
const KINDS = ["CORPORATION", "INDIVIDUAL", "ID_NUMBER_ORG"] as const;
type Kind = (typeof KINDS)[number];
// `add` opens the quick add entity sheet over the list (the chart's root box opens the same sheet).
const entities = createRoute({
  getParentRoute: () => app,
  path: "/org/entities", staticData: { access: readRequirement("/org/entities"), floorplan: "canvas" },
  validateSearch: (s: Record<string, unknown>): { add?: boolean; correction?: string; as_of?: string; known_at?: string; bulk?: "paste" | "import" } => ({ add: flag(s.add), correction: str(s.correction), as_of: str(s.as_of), known_at: str(s.known_at), bulk: s.bulk === "paste" || s.bulk === "import" ? s.bulk : undefined }),
  beforeLoad: ({ search, location }) => { throw redirect({ to: "/org", search: { ...search, tab: "entities" }, hash: location.hash, replace: true }); },
});
// `kind` and `name` carry what the quick sheet already chose into the full certificate wizard.
const newEntity = createRoute({
  getParentRoute: () => app,
  path: "/org/entities/new", staticData: { access: readRequirement("/org/entities/new"), floorplan: "P-04", pattern: "wizard" },
  validateSearch: (s: Record<string, unknown>): { kind?: Kind; name?: string } => ({ kind: KINDS.includes(s.kind as Kind) ? (s.kind as Kind) : undefined, name: str(s.name) }),
  component: lazyRouteComponent(screen(() => import("../features/entity/ui/entity-wizard")), "NewEntityScreen"),
  pendingComponent: () => createElement(ReadSkeleton, { layout: "form" }),
});
const entity = createRoute({
  getParentRoute: () => app,
  path: "/org/entities/$id", staticData: { access: "signed-in", floorplan: "P-02", pattern: "record" },
  // `wp` opens the workplaces tab with that workplace selected (setup and Home link straight to it). `reissue` opens the
  // certificate reissue sheet for that registration (its one host; the workplace panel on the chart links here).
  validateSearch: (s: Record<string, unknown>): { wp?: string; as_of?: string; known_at?: string; tab?: Tab; reissue?: string; nts?: string } => ({ wp: str(s.wp), as_of: str(s.as_of), known_at: str(s.known_at), tab: TABS.includes(s.tab as Tab) ? s.tab as Tab : undefined, reissue: str(s.reissue), nts: str(s.nts) }),
  component: lazyRouteComponent(screen(() => import("../features/entity/ui/entity-record")), "EntityScreen"),
  pendingComponent: () => createElement(ReadSkeleton, { layout: "record" }),
});
const newWorkplace = createRoute({ getParentRoute: () => app, path: "/org/entities/$id/workplaces/new", staticData: { access: readRequirement("/org/entities/$id/workplaces/new"), floorplan: "canvas", pattern: "canvas" }, component: lazyRouteComponent(screen(load), "NewWorkplaceScreen") });

const entityBulk = createRoute({ getParentRoute: () => app, path: "/org/entities/bulk", staticData: { access: readRequirement("/org/entities/bulk"), floorplan: "canvas", pattern: "canvas" }, validateSearch: (s: Record<string, unknown>): { mode: "paste" | "import" } => ({ mode: s.mode === "paste" ? "paste" : "import" }), component: lazyRouteComponent(screen(load), "EntityBulkScreen") });

export const entityRoutes = [entityBulk, entities, newEntity, entity, newWorkplace];
