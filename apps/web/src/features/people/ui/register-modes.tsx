// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { buttonClass } from "../../../ui/button/button-class";
import { SegmentedNav } from "../../../ui/button/segmented-nav";

type Mode = "one" | "run" | "paste" | "file";

/** The ways to register, sitting together in the head of the pages they lead to. */
export function RegisterModes({ current }: { current: Mode }) {
  const link = (id: Mode) => ({
    key: id,
    "aria-current": id === current ? ("page" as const) : undefined,
    className: buttonClass("secondary", { size: "sm" }),
    children: t(`register.mode.${id}`),
  });
  return (
    <SegmentedNav label={t("register.mode.label")}>
      <Link to="/people/new" search={{}} {...link("one")} />
      <Link to="/people/run" {...link("run")} />
      <Link to="/people/import" search={{ mode: "paste" }} {...link("paste")} />
      <Link to="/people/import" search={{}} {...link("file")} />
    </SegmentedNav>
  );
}
