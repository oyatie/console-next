// SPDX-License-Identifier: LicenseRef-Proprietary
//! Shared approval source catalog labels and cross-source inbox pagination.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct LocalizedLabel {
    pub ko: String,
}

#[derive(Deserialize)]
pub(super) struct SourceCatalog {
    pub ko: String,
    pub payroll: LocalizedLabel,
}

pub(super) fn source_catalog() -> Result<SourceCatalog, KernelError> {
    serde_json::from_str(include_str!(
        "../../../../packages/i18n/src/catalogs/approval-sources.json"
    ))
    .map_err(db)
}

pub(super) struct ProjectedItem {
    pub id: String,
    pub source_key: &'static str,
    pub source_label: String,
    pub box_name: String,
    pub sort_at: OffsetDateTime,
    pub sort_id: Uuid,
    pub document: Value,
}

pub(super) fn merge_page(
    all: Vec<ProjectedItem>,
    q: &ListQuery,
    after: Option<(OffsetDateTime, Uuid)>,
) -> Value {
    let mut counts: BTreeMap<&'static str, usize> = BOXES.into_iter().map(|b| (b, 0)).collect();
    let mut source_counts: BTreeMap<&'static str, (String, usize)> = BTreeMap::new();
    let mut focused: Value = Value::Null;
    let mut in_box: Vec<ProjectedItem> = Vec::new();

    for item in all {
        if let Some(slot) = counts.get_mut(item.box_name.as_str()) {
            *slot += 1;
        }
        if item.box_name == q.box_name {
            if q.focus.as_deref() == Some(item.id.as_str()) {
                focused = item.document.clone();
            }
            let entry = source_counts
                .entry(item.source_key)
                .or_insert_with(|| (item.source_label.clone(), 0));
            entry.1 += 1;
            in_box.push(item);
        }
    }

    in_box.sort_by(|a, b| (b.sort_at, b.sort_id).cmp(&(a.sort_at, a.sort_id)));
    if let Some((after_at, after_id)) = after {
        in_box.retain(|item| (item.sort_at, item.sort_id) < (after_at, after_id));
    }

    let limit = q.limit.unwrap_or(50);
    let has_more = in_box.len() > limit;
    in_box.truncate(limit);
    let next_cursor = if has_more {
        in_box
            .last()
            .map(|last| format!("{}~{}", last.sort_at.unix_timestamp_nanos(), last.sort_id))
    } else {
        None
    };

    let items: Vec<Value> = in_box.into_iter().map(|item| item.document).collect();
    let sources: Vec<Value> = source_counts
        .into_iter()
        .map(|(key, (label, count))| json!({ "key": key, "label": label, "count": count }))
        .collect();

    json!({
        "items": items,
        "focused": focused,
        "counts": counts,
        "sources": sources,
        "next_cursor": next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(
        id: &str,
        source_key: &'static str,
        box_name: &str,
        secs: i64,
        sort_id: Uuid,
    ) -> ProjectedItem {
        ProjectedItem {
            id: id.to_owned(),
            source_key,
            source_label: source_key.to_owned(),
            box_name: box_name.to_owned(),
            sort_at: OffsetDateTime::from_unix_timestamp(secs).expect("valid ts"),
            sort_id,
            document: json!({ "id": id, "box": box_name, "source": { "key": source_key } }),
        }
    }

    #[test]
    fn merges_sources_counts_focus_and_paginates_stably() {
        let id1 = Uuid::from_u128(1);
        let id2 = Uuid::from_u128(2);
        let id3 = Uuid::from_u128(3);
        let all = vec![
            item("org_change:1", "org_change", "pending", 100, id1),
            item("payroll_run:2", "payroll", "pending", 200, id2),
            item("payroll_run:3", "payroll", "completed", 300, id3),
        ];
        let q = ListQuery {
            box_name: "pending".into(),
            q: None,
            source: None,
            focus: Some("org_change:1".into()),
            cursor: None,
            limit: Some(1),
        };
        let page1 = merge_page(all, &q, None);
        assert_eq!(page1["counts"]["pending"], 2);
        assert_eq!(page1["counts"]["completed"], 1);
        assert_eq!(page1["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(page1["items"][0]["id"], "payroll_run:2");
        assert_eq!(page1["focused"]["id"], "org_change:1");
        assert!(page1["next_cursor"].as_str().is_some());
    }
}
