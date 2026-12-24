// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { numberHolder } from "../api";
import { peopleRefusal } from "./register-text";
import type { RegisterForm } from "./use-register-form";

const FIELDS: Record<string, MessageId> = { name: "register.name", work_email: "facts.workEmail", hire_date: "register.hire" };

/** What the server refused a registration for, a taken employee number named with who holds it. */
export const RegisterError = ({ form: { reg, d } }: { form: RegisterForm }) => (
  <CommandError error={reg.error} live="assertive" fieldLabel={(field) => FIELDS[field] && t(FIELDS[field])} own={(code) => (code === "employee_number_taken" && d.numberMode === "manual" && d.number.trim() ? t(`people.new.numberTaken.${numberHolder(reg.error)}`, { number: d.number.trim() }) : peopleRefusal(code))} />
);
