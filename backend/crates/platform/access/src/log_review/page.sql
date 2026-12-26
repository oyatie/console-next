-- SPDX-License-Identifier: LicenseRef-Proprietary
SELECT a.id AS event_id,a.created_at,ARRAY[]::text[] AS flags FROM ordinary_audit_events a
WHERE a.org_id=$1 AND a.created_at >= $2 AND a.created_at < $3 AND a.after_snap ? 'self_read'
  AND ($4::timestamptz IS NULL OR (a.created_at,a.id)>($4,$5))
  AND ($7::timestamptz IS NULL OR a.created_at < $7)
  {filters}
ORDER BY a.created_at,a.id LIMIT $6
