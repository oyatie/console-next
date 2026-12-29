// SPDX-License-Identifier: LicenseRef-Proprietary
import { Building2 } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { focusOnOpen, openOnOpen } from "../../../lib/react/focus-once";
import { PathPicker } from "../../../ui/path-picker/path-picker";
import type { PlaceOption } from "../domain/register-place";
import { PlacePath } from "./place-path";
import { placeText } from "./register-text";

/** The search of a place and its list, which come after the form. `focus`: the box that stood here had it; "open": and was pressed. */
export function PlacePick({ options, units, value, onChange, onUnknown, placeholder, invalid, focus }: {
  options: PlaceOption[];
  units: components["schemas"]["OrgUnitHead"][];
  value: string;
  onChange: (id: string) => void;
  onUnknown: (text: string) => void;
  placeholder: string;
  invalid: boolean;
  focus?: "held" | "open";
}) {
  return (
    <div ref={focus === "open" ? openOnOpen : focus ? focusOnOpen : undefined}>
      <PathPicker
        options={options.map((o) => ({ id: o.unit.id, text: placeText(units, o), name: o.unit.name, content: <PlacePath option={o} units={units} />, count: t("register.place.count", { n: o.unit.headcount }) }))}
        icon={<Building2 size={16} aria-hidden />}
        openLabel={t("register.place.open")}
        value={value}
        onChange={onChange}
        onUnknown={onUnknown}
        placeholder={placeholder}
        label={t("register.place.label")}
        invalid={invalid}
      />
    </div>
  );
}
