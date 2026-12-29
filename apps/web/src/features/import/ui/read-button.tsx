// SPDX-License-Identifier: LicenseRef-Proprietary
import { use, useEffect, useState, type ComponentProps } from "react";
import { t } from "@console/i18n";
import { announce } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import { Reading } from "./use-sheet-answers";
import css from "./import.module.css";

/**
 * Has the file read again. While it is read, the one that was pressed says so in its own place, and it keeps the focus
 * for as long as the page is `busy`. `onClick` returns false where the file is not read.
 */
export function ReadButton({ busy, onClick, children, ...rest }: Omit<ComponentProps<typeof Button>, "onClick"> & { busy: boolean; onClick: () => unknown }) {
  const reading = use(Reading);
  const [pressed, setPressed] = useState(false);
  const [was, setWas] = useState(busy);
  if (was !== busy) {
    setWas(busy);
    if (!busy) setPressed(false);
  }
  const says = pressed && reading;
  useEffect(() => { if (says) announce(t("import.reading")); }, [says]);
  return (
    <Button {...rest} pending={busy} onClick={() => setPressed(onClick() !== false)}>
      {says ? <><bdi className={css.words}>{children}</bdi><bdi className={css.reading}>{t("importSheet.reading")}</bdi></> : children}
    </Button>
  );
}
