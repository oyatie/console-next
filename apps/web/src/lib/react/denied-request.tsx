// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { t } from "@console/i18n";
import { chunk } from "../chunk-guard";
import { Button } from "../../ui/button/button";
import { Skeleton } from "../../ui/skeleton/skeleton";

type RequestForm = (typeof import("./denied-request-form"))["DeniedRequestForm"];

/** "request access": opens an on-demand form where reason chips and an optional note are submitted to access granters. */
export function RequestAccess({ screen }: { screen: string }) {
  const [open, setOpen] = useState(false);
  // The form's code is fetched while the refusal shows, so the press draws the form at its full size in its own commit:
  // drawn after a later fetch, it grew under the reader and pushed what sits below it down the page.
  const [form, setForm] = useState<{ Form: RequestForm } | { error: unknown }>();
  useEffect(() => {
    let live = true;
    chunk(import("./denied-request-form")).then(
      (m) => live && setForm({ Form: m.DeniedRequestForm }),
      (error: unknown) => live && setForm({ error }),
    );
    return () => { live = false; };
  }, []);
  if (!open) return <Button variant="primary" onClick={() => setOpen(true)}>{t("common.denied.request")}</Button>;
  if (form && "error" in form) throw form.error;
  return form ? <form.Form screen={screen} /> : <Skeleton bones={["line", "line"]} />;
}
