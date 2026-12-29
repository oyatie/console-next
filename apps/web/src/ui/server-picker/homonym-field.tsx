// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { Input, Label, Text, TextField } from "react-aria-components";
import { t } from "@console/i18n";
import { leaveImeKey } from "../../lib/pure/ime";
import { suffixMatches, SUFFIX } from "./homonym";
import css from "./server-picker.module.css";

/** The question for a pick that shares its name with others: the last digits of its code. The answer that fits is taken as typed. */
export function HomonymField({ option, count, onMatch, isReadOnly, isDisabled }: {
  option: { id: string; name: string; code?: string };
  count: number;
  onMatch: () => void;
  isReadOnly?: boolean;
  isDisabled?: boolean;
}) {
  const [suffix, setSuffix] = useState("");
  const confirm = (text: string) => {
    if (isReadOnly || isDisabled) return;
    setSuffix(text);
    if (suffixMatches(option, text)) onMatch();
  };
  return (
    <TextField className={`field ${css.homonym}`} value={suffix} onChange={confirm} isRequired isReadOnly={isReadOnly} isDisabled={isDisabled}>
      <Label className="field__label">{t("uiServerPicker.homonym", { count, digits: SUFFIX })}</Label>
      <Input className={`field__input ${css.suffix}`} inputMode="numeric" maxLength={SUFFIX} autoComplete="off" onKeyDownCapture={leaveImeKey} />
      <Text slot="description" className={css.sub}>{t("uiServerPicker.homonym.echo", { name: option.name, code: option.code ?? "" })}</Text>
    </TextField>
  );
}
