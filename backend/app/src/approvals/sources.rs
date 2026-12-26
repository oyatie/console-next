// SPDX-License-Identifier: LicenseRef-Proprietary
//! Shared approval source catalog labels and bounded cross-source pagination.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct SourceLabel {
    pub ko: String,
}

#[derive(Deserialize)]
pub(super) struct SourceCatalog {
    pub ko: String,
    pub payroll: SourceLabel,
    pub leave: SourceLabel,
}

pub(super) fn source_catalog() -> Result<SourceCatalog, KernelError> {
    serde_json::from_str(include_str!(
        "../../../../packages/i18n/src/catalogs/approval-sources.json"
    ))
    .map_err(db)
}

pub(super) struct ProjectedItem {
    pub sort_at: OffsetDateTime,
    pub sort_id: Uuid,
    pub document: Value,
}

pub(super) struct SourcePage {
    pub source_key: &'static str,
    pub source_label: String,
    pub items: Vec<ProjectedItem>,
    pub focused: Option<Value>,
    pub box_counts: BTreeMap<&'static str, usize>,
    pub in_box_count: usize,
}

impl SourcePage {
    pub(super) fn empty(source_key: &'static str, source_label: String) -> Self {
        Self {
            source_key,
            source_label,
            items: Vec::new(),
            focused: None,
            box_counts: BOXES.into_iter().map(|b| (b, 0)).collect(),
            in_box_count: 0,
        }
    }
}

pub(super) fn merge_bounded_pages(pages: Vec<SourcePage>, q: &ListQuery) -> Value {
    let mut counts: BTreeMap<&'static str, usize> = BOXES.into_iter().map(|b| (b, 0)).collect();
    let mut source_counts: BTreeMap<&'static str, (String, usize)> = BTreeMap::new();
    let mut focused: Value = Value::Null;
    let mut in_box: Vec<ProjectedItem> = Vec::new();

    for page in pages {
        for (box_name, count) in page.box_counts {
            if let Some(slot) = counts.get_mut(box_name) {
                *slot += count;
            }
        }
        if page.in_box_count > 0 {
            source_counts.insert(page.source_key, (page.source_label, page.in_box_count));
        }
        if focused.is_null()
            && let Some(doc) = page.focused
        {
            focused = doc;
        }
        in_box.extend(page.items);
    }

    in_box.sort_by_key(|a| std::cmp::Reverse((a.sort_at, a.sort_id)));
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
            sort_at: OffsetDateTime::from_unix_timestamp(secs).expect("valid ts"),
            sort_id,
            document: json!({ "id": id, "box": box_name, "source": { "key": source_key } }),
        }
    }

    #[test]
    fn merges_bounded_source_pages_with_focus_counts_and_cursor() {
        let id1 = Uuid::from_u128(1);
        let id2 = Uuid::from_u128(2);
        let mut org_counts: BTreeMap<&'static str, usize> =
            BOXES.into_iter().map(|b| (b, 0)).collect();
        org_counts.insert("pending", 1);
        let org_item = item("org_change:1", "org_change", "pending", 100, id1);
        let focus_doc = org_item.document.clone();
        let org_page = SourcePage {
            source_key: "org_change",
            source_label: "org_change".into(),
            items: vec![org_item],
            focused: Some(focus_doc),
            box_counts: org_counts,
            in_box_count: 1,
        };

        let mut leave_counts: BTreeMap<&'static str, usize> =
            BOXES.into_iter().map(|b| (b, 0)).collect();
        leave_counts.insert("pending", 1);
        leave_counts.insert("completed", 1);
        let leave_page = SourcePage {
            source_key: "leave",
            source_label: "leave".into(),
            items: vec![item("leave:2", "leave", "pending", 200, id2)],
            focused: None,
            box_counts: leave_counts,
            in_box_count: 1,
        };

        let q = ListQuery {
            box_name: "pending".into(),
            q: None,
            source: None,
            focus: Some("org_change:1".into()),
            cursor: None,
            limit: Some(1),
        };
        let page1 = merge_bounded_pages(vec![org_page, leave_page], &q);
        assert_eq!(page1["counts"]["pending"], 2);
        assert_eq!(page1["counts"]["completed"], 1);
        assert_eq!(page1["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(page1["items"][0]["id"], "leave:2");
        assert_eq!(page1["focused"]["id"], "org_change:1");
        assert!(page1["next_cursor"].as_str().is_some());
    }
}
