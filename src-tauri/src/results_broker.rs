//! One bounded, correlated read-only request at a time.
use serde_json::Value;
use std::sync::{mpsc, Mutex};

const MAX_PAGE_BYTES: usize = 512 * 1024;
type Pending = (u32, mpsc::SyncSender<Value>);

#[derive(Default)]
pub struct ResultsBroker {
    inner: Mutex<(u32, Option<Pending>)>,
}

impl ResultsBroker {
    pub fn begin(&self) -> Result<(u32, mpsc::Receiver<Value>), String> {
        let mut inner = self.inner.lock().map_err(|_| "Trefferkanal gesperrt")?;
        if inner.1.is_some() {
            return Err("Trefferkanal beschäftigt".into());
        }
        let id = inner.0.checked_add(1).ok_or("Trefferkanal erschöpft")?;
        let (sender, receiver) = mpsc::sync_channel(1);
        *inner = (id, Some((id, sender)));
        Ok((id, receiver))
    }

    pub fn clear(&self, id: u32) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner.1.as_ref().is_some_and(|pending| pending.0 == id) {
                inner.1 = None;
            }
        }
    }

    pub fn reply(&self, id: u32, page: Value) -> Result<(), String> {
        let inner = self.inner.lock().map_err(|_| "Trefferkanal gesperrt")?;
        let pending = inner.1.as_ref().ok_or("Keine offene Trefferanfrage")?;
        if pending.0 != id {
            return Err("Veraltete Trefferanfrage".into());
        }
        if !valid_page(&page) {
            return Err("Ungültige Trefferantwort".into());
        }
        // Keep the reservation until the requester has received the response.
        pending
            .1
            .try_send(page)
            .map_err(|_| "Trefferantwort nicht mehr erwartet".into())
    }
}

fn valid_page(page: &Value) -> bool {
    let Some(object) = page.as_object() else {
        return false;
    };
    let allowed = [
        "status",
        "session",
        "revision",
        "offset",
        "total",
        "nextOffset",
        "searching",
        "limitReached",
        "rows",
        "theme",
        "selectionApplied",
        "actionApplied",
        "actions",
        "summary",
        "filtered",
        "sourceTotal",
        "folders",
    ];
    let row_keys = [
        "index",
        "name",
        "path",
        "nameTruncated",
        "pathTruncated",
        "kind",
        "sizeBytes",
        "modifiedAt",
        "selected",
        "previewed",
    ];
    let Some(rows) = object.get("rows").and_then(Value::as_array) else {
        return false;
    };
    object.get("status").and_then(Value::as_str) == Some("ok")
        && object.len() == allowed.len()
        && object.keys().all(|key| allowed.contains(&key.as_str()))
        && object
            .get("session")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
        && object
            .get("revision")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= 9_007_199_254_740_991)
        && object
            .get("offset")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= 20_000)
        && object
            .get("total")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= 20_000)
        && object
            .get("nextOffset")
            .is_some_and(|v| v.is_null() || v.as_u64().is_some_and(|n| n <= 20_000))
        && object.get("searching").is_some_and(Value::is_boolean)
        && object.get("limitReached").is_some_and(Value::is_boolean)
        && object
            .get("theme")
            .and_then(Value::as_str)
            .is_some_and(|s| ["cyan", "purple", "green", "orange"].contains(&s))
        && object
            .get("selectionApplied")
            .is_some_and(|v| v.is_null() || v.is_boolean())
        && object
            .get("actionApplied")
            .is_some_and(|v| v.is_null() || v.is_boolean())
        && object.get("actions").is_some_and(valid_actions)
        && valid_filter_projection(object)
        && object.get("folders").is_some_and(|folders| {
            folders.is_null()
                || valid_folders(folders, object.get("sourceTotal").and_then(Value::as_u64))
        })
        && object.get("summary").is_some_and(|summary| {
            summary.is_null()
                || valid_summary(summary, object.get("sourceTotal").and_then(Value::as_u64))
        })
        && rows.len() <= 64
        && rows.iter().all(|row| {
            row.as_object().is_some_and(|r| {
                r.len() == row_keys.len()
                    && r.keys().all(|key| row_keys.contains(&key.as_str()))
                    && r.values().all(|v| !v.is_array() && !v.is_object())
            })
        })
        && serde_json::to_vec(page).is_ok_and(|bytes| bytes.len() <= MAX_PAGE_BYTES)
}

fn valid_filter_projection(object: &serde_json::Map<String, Value>) -> bool {
    let (Some(filtered), Some(source), Some(total), Some(session)) = (
        object.get("filtered").and_then(Value::as_bool),
        object.get("sourceTotal").and_then(Value::as_u64),
        object.get("total").and_then(Value::as_u64),
        object.get("session").and_then(Value::as_str),
    ) else {
        return false;
    };
    if source > 20_000 || source < total || session.starts_with("filter:") != filtered {
        return false;
    }
    if !filtered {
        return source == total;
    }
    object.get("selectionApplied").is_some_and(Value::is_null)
        && object.get("actionApplied").is_some_and(Value::is_null)
        && object.get("actions").is_some_and(|actions| {
            ["copy", "move", "zip", "trash"]
                .iter()
                .all(|key| actions.get(*key).and_then(Value::as_bool) == Some(false))
        })
}

fn valid_folders(value: &Value, total: Option<u64>) -> bool {
    let (Some(folders), Some(total)) = (value.as_object(), total) else {
        return false;
    };
    let (Some(groups), Some(other), Some(unknown)) = (
        folders.get("groups").and_then(Value::as_array),
        folders.get("otherCount").and_then(Value::as_u64),
        folders.get("unknownCount").and_then(Value::as_u64),
    ) else {
        return false;
    };
    if folders.len() != 3
        || total > 20_000
        || groups.len() > 12
        || other > total
        || unknown > total
        || (other > 0 && groups.len() != 12)
    {
        return false;
    }
    let mut previous = total;
    let mut sum = other + unknown;
    for group in groups {
        let Some(group) = group.as_object() else {
            return false;
        };
        let (Some(label), Some(count)) = (
            group.get("label").and_then(Value::as_str),
            group.get("count").and_then(Value::as_u64),
        ) else {
            return false;
        };
        if group.len() != 2
            || label.is_empty()
            || label.chars().take(257).count() > 256
            || count == 0
            || count > previous
        {
            return false;
        }
        previous = count;
        sum += count;
    }
    sum == total
}

fn valid_summary(value: &Value, total: Option<u64>) -> bool {
    let (Some(summary), Some(total)) = (value.as_object(), total) else {
        return false;
    };
    if summary.len() != 9 || total > 20_000 {
        return false;
    }
    let mut sum = 0;
    for key in ["image", "document", "audio", "other"] {
        let Some(count) = summary.get(key).and_then(Value::as_u64) else {
            return false;
        };
        if count > total {
            return false;
        }
        sum += count;
    }
    sum == total
        && valid_years(summary, total)
        && valid_sizes(summary.get("sizes"), total)
        && summary
            .get("totalBytes")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= 9_007_199_254_740_991)
}

fn valid_years(summary: &serde_json::Map<String, Value>, total: u64) -> bool {
    let (Some(years), Some(older), Some(undated)) = (
        summary.get("years").and_then(Value::as_array),
        summary.get("olderYears").and_then(Value::as_u64),
        summary.get("undated").and_then(Value::as_u64),
    ) else {
        return false;
    };
    if years.len() > 5 || older > total || undated > total || (older > 0 && years.len() != 5) {
        return false;
    }
    let mut previous = i64::MAX;
    let mut sum = older + undated;
    for entry in years {
        let Some(entry) = entry.as_object() else {
            return false;
        };
        let (Some(year), Some(count)) = (
            entry.get("year").and_then(Value::as_i64),
            entry.get("count").and_then(Value::as_u64),
        ) else {
            return false;
        };
        if entry.len() != 2
            || !(-300_000..=300_000).contains(&year)
            || year >= previous
            || count == 0
            || count > total
        {
            return false;
        }
        previous = year;
        sum += count;
    }
    sum == total
}

fn valid_sizes(value: Option<&Value>, total: u64) -> bool {
    let Some(sizes) = value.and_then(Value::as_array) else {
        return false;
    };
    if sizes.len() != 7 {
        return false;
    }
    let mut sum = 0;
    for size in sizes {
        let Some(count) = size.as_u64() else {
            return false;
        };
        if count > total {
            return false;
        }
        sum += count;
    }
    sum == total
}

fn valid_actions(value: &Value) -> bool {
    let Some(actions) = value.as_object() else {
        return false;
    };
    actions.len() == 5
        && actions
            .get("selectedCount")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= 20_000)
        && ["copy", "move", "zip", "trash"]
            .iter()
            .all(|key| actions.get(*key).is_some_and(Value::is_boolean))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page() -> Value {
        json!({"status":"ok","session":"test","revision":0,"offset":0,"total":0,
            "nextOffset":null,"searching":false,"limitReached":false,"rows":[],"theme":"cyan","selectionApplied":null,"actionApplied":null,
            "actions":{"selectedCount":0,"copy":false,"move":false,"zip":false,"trash":false},"summary":null,"filtered":false,"sourceTotal":0,"folders":null})
    }

    #[test]
    fn summary_counts_are_bounded_and_match_total() {
        let valid = json!({"image":1,"document":2,"audio":0,"other":0,"totalBytes":10,
            "years":[{"year":2026,"count":2}],"olderYears":0,"undated":1,"sizes":[0,3,0,0,0,0,0]});
        assert!(valid_summary(&valid, Some(3)));
        assert!(!valid_summary(&valid, Some(2)));
        let mut invalid = valid.clone();
        invalid["totalBytes"] = json!(9_007_199_254_740_992_u64);
        assert!(!valid_summary(&invalid, Some(3)));
        invalid = valid.clone();
        invalid["years"] = json!([{"year":2026,"count":1},{"year":2026,"count":1}]);
        assert!(!valid_summary(&invalid, Some(3)));
        invalid = valid.clone();
        invalid["sizes"] = json!([0, 2, 0, 0, 0, 0, 0]);
        assert!(!valid_summary(&invalid, Some(3)));
        invalid = valid;
        invalid["path"] = json!("/private");
        assert!(!valid_summary(&invalid, Some(3)));
    }

    #[test]
    fn folders_reject_private_fields_and_bad_counts() {
        let valid = json!({"groups":[{"label":"A","count":2}],"otherCount":0,"unknownCount":1});
        assert!(valid_folders(&valid, Some(3)));
        assert!(!valid_folders(&valid, Some(4)));
        let mut invalid = valid.clone();
        invalid["groups"][0]["folderKey"] = json!("private");
        assert!(!valid_folders(&invalid, Some(3)));
        invalid = valid;
        invalid["groups"][0]["label"] = json!("a".repeat(257));
        assert!(!valid_folders(&invalid, Some(3)));
    }

    #[test]
    fn filtered_projection_has_no_action_authority() {
        let mut filtered = page();
        filtered["filtered"] = json!(true);
        filtered["session"] = json!("filter:test");
        filtered["sourceTotal"] = json!(4);
        assert!(valid_page(&filtered));
        filtered["actions"]["copy"] = json!(true);
        assert!(!valid_page(&filtered));
        filtered["actions"]["copy"] = json!(false);
        filtered["session"] = json!("test");
        assert!(!valid_page(&filtered));
    }

    #[test]
    fn broker_bounds_and_correlates_requests() {
        let broker = ResultsBroker::default();
        let (first, rx) = broker.begin().unwrap();
        assert!(broker.begin().is_err());
        assert!(broker.reply(first + 1, page()).is_err());
        let mut invalid = page();
        invalid["pathKey"] = json!("private");
        assert!(broker.reply(first, invalid).is_err());
        assert!(broker.reply(first, page()).is_ok());
        assert_eq!(rx.try_recv().unwrap(), page());
        broker.clear(first);
        let (second, _) = broker.begin().unwrap();
        assert_ne!(first, second);
        broker.clear(first);
        assert!(broker.begin().is_err());
        broker.clear(second);
        assert!(broker.begin().is_ok());
    }
}
