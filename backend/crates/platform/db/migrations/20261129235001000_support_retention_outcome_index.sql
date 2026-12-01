-- no-transaction
-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — locate a ticket's support replay payloads without scanning another ticket's outcomes.
-- contract-of: 20261129235000000
CREATE INDEX CONCURRENTLY support_outcomes_by_ticket
    ON command_outcomes(org_id,support_command_ticket(command,result,touched),id)
    WHERE command LIKE 'POST /api/v1/support/%';
