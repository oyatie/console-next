// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ComponentProps } from "react";
import { t } from "@console/i18n";
import { announce } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import css from "./import.module.css";

/** Has the file read again. While it is `busy`, the one that was pressed says so in its own place, and keeps the focus. */
export function ReadButton({ busy, onClick, children, ...rest }: ComponentProps<typeof Button> & { busy: boolean }) {
  const [pressed, setPressed] = useState(false);
  const [was, setWas] = useState(busy);
  if (was !== busy) {
    setWas(busy);
    if (!busy) setPressed(false);
  }
  return (
    <Button {...rest} pending={busy} onClick={(e) => (setPressed(true), announce(t("import.reading")), onClick?.(e))}>
      {pressed && busy ? <><bdi className={css.words}>{children}</bdi><bdi className={css.reading}>{t("importSheet.reading")}</bdi></> : children}
    </Button>
  );
}
