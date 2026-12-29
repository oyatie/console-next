-- SPDX-License-Identifier: LicenseRef-Proprietary
AND ($9::text IS NULL OR EXISTS (SELECT 1 FROM unnest(f.flags) flag WHERE strpos(flag,$9)>0) OR EXISTS (
  SELECT 1 FROM unnest(ARRAY[
    CASE WHEN a.emptied_at IS NULL THEN COALESCE(a.actor_display,(SELECT u.display_name FROM person_accounts_current u
      WHERE u.org_id=a.org_id AND u.id=a.actor),'') END, a.actor::text, a.ip, a.action, a.target_type,
    COALESCE(a.principal_type,a.after_snap->>'principal_type',''),
    {outcome},
    COALESCE(a.after_snap->>'subject_count','0'), a.after_snap->>'export_purpose',
    a.after_snap->>'row_count',
    (a.occurred_at AT TIME ZONE ($8::jsonb->>'time_zone'))::text, (a.created_at AT TIME ZONE ($8::jsonb->>'time_zone'))::text
  ]) field WHERE strpos(lower(field),$9)>0
))
