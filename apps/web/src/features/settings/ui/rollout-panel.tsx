// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { QueryState } from "../../../lib/react/query-state";
import { consoleRolloutQuery } from "../../../reference/settings/api";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import s from "./settings-hub.module.css";

export function RolloutPanel() {
  const q = useQuery(consoleRolloutQuery);

  return (
    <div className={s.stack}>
      <Card title={t("settingsHub.rollout.title")}>
        <QueryState q={q} inline own={() => t("settingsHub.unknown")}>
          {(data) => (
            <div className={s.stack}>
              {/* The kill switch is the operator's emergency lever, set outside the product; this row only reports it. */}
              <div className={s.row}>
                <span>{t("settingsHub.rollout.killSwitchTitle")}</span>
                <Chip tone={data.kill_switch_active ? "warn" : "ok"}>
                  {t(
                    data.kill_switch_active
                      ? "settingsHub.rollout.killSwitchActive"
                      : "settingsHub.rollout.killSwitchInactive",
                  )}
                </Chip>
              </div>
            </div>
          )}
        </QueryState>
      </Card>
    </div>
  );
}
