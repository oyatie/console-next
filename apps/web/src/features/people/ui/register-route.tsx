// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { getRouteApi } from "@tanstack/react-router";
import { chunk } from "../../../lib/chunk-guard";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { useRegisterForm } from "./use-register-form";

const RegisterDesk = lazy(() => chunk(import("./register-desk")).then((m) => ({ default: m.RegisterDesk })));
const RegisterSheet = lazy(() => chunk(import("./register-sheet")).then((m) => ({ default: m.RegisterSheet })));

const route = getRouteApi("/app/people/new");

/**
 * /people/new: a page of its own on a desktop, the registration sheet over the roster below that width; what is typed
 * outlives a change of width, and closing keeps the roster's filters.
 */
export function RegisterRoute() {
  const { unit } = route.useSearch();
  const navigate = route.useNavigate();
  const desktop = useIsDesktop();
  // PeopleRoute checks the registration grant before mounting the form or the roster; the server keeps a scoped one inside its scope.
  const form = useRegisterForm({
    preset: unit,
    // The page stands on its own, so it goes on to the next person; the sheet gives the roster back.
    goesOn: desktop,
    // The form's own ways out: closing has asked already, a saved form has nothing to lose, and an answer is where it leads.
    onClose: () => void navigate({ to: "/people", search: (prev) => prev, ignoreBlocker: true }),
    onOpen: (id) => void navigate({ to: "/people/$id", params: { id }, search: {}, ignoreBlocker: true }),
    onRehire: (id) => void navigate({ to: "/people/$id", params: { id }, search: { act: "rehire" }, ignoreBlocker: true }),
  });
  return desktop
    ? <Suspense fallback={<ReadSkeleton layout="form" />}><RegisterDesk form={form} onInvite={(id) => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: id } })} /></Suspense>
    : <Suspense fallback={null}><RegisterSheet form={form} /></Suspense>;
}
