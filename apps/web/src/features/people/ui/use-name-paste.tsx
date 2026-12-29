// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ClipboardEvent } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { handRows } from "../../../lib/handed-rows";
import { buttonClass } from "../../../ui/button/button-class";
import { onAccountChange } from "../api";

onAccountChange(() => handRows(""));

/**
 * Rows of a sheet pasted into a name are several people or several fields, never one name: they are kept beside it, with the
 * way to the import that takes them, until a name is typed. `field` goes on the name's input, whose browser would join them.
 */
export function useNamePaste() {
  const [rows, setRows] = useState("");
  const onPaste = (e: ClipboardEvent<HTMLInputElement>) => {
    const text = e.clipboardData.getData("text/plain");
    // One copied cell ends in a line break of its own.
    if (!/[\t\r\n]/.test(text.replace(/[\r\n]+$/, ""))) return;
    e.preventDefault();
    setRows(text);
  };
  return {
    field: { onPaste, onInput: () => setRows("") },
    pasted: rows ? <>{t("register.paste.rows")} <Link to="/people/import" search={{ mode: "paste" }} className={buttonClass("secondary", { size: "sm" })} onClick={() => handRows(rows)}>{t("import.title")}</Link></> : undefined,
  };
}
