// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ComponentProps } from "react";
import { chunk } from "../../../lib/chunk-guard";

const FixEmpno = lazy(() => chunk(import("./fix-empno")).then(m => ({ default: m.FixEmpno })));
const CardActions = lazy(() => chunk(import("./person-act")).then(m => ({ default: m.CardActions })));

export function CardActionSheets(props: ComponentProps<typeof CardActions>) {
  const { c, act, onOpen, onClose } = props;
  return <>
    <Suspense fallback={null}>{act === "empno" && <FixEmpno c={c} onClose={onClose} onCorrect={() => onOpen("fix:employee_number")} />}</Suspense>
    <Suspense fallback={null}><CardActions {...props} /></Suspense>
  </>;
}
