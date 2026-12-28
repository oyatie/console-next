// SPDX-License-Identifier: LicenseRef-Proprietary
import { Component, lazy, Suspense, type ComponentProps, type ReactNode } from "react";
import { t } from "@console/i18n";
import { Skeleton } from "../skeleton/skeleton";
import { loadCalendar } from "./load-calendar";

const DateCalendar = lazy(() => loadCalendar().then(m => ({ default: m.DateCalendar })));

class PartBoundary extends Component<{ failed: string; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  render() { return this.state.failed ? <div role="alert">{this.props.failed}</div> : this.props.children; }
}

/** A part that loads when it is asked for: while it comes, a placeholder; when its chunk cannot load, the line `failed`, and what stands around it stays usable. */
export const LazyPart = ({ failed, children }: { failed: string; children: ReactNode }) => (
  <PartBoundary failed={failed}><Suspense fallback={<Skeleton bones={["block"]} label={t("common.loading")} />}>{children}</Suspense></PartBoundary>
);

/** The calendar beside a field that takes a typed date. */
export const LazyCalendar = (props: ComponentProps<typeof DateCalendar>) => <LazyPart failed={t("uiDate.calendar.failed")}><DateCalendar {...props} /></LazyPart>;
