use anyhow::{anyhow, ensure, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use uuid::Uuid;

#[cfg(any(test, all(feature = "cloudkit", target_vendor = "apple")))]
mod engine {
    use super::*;
    use chrono::Utc;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, Debug, Clone)]
    pub(super) struct Event {
        key: String,
        operation: String,
        at: String,
        version: i64,
        payload: Value,
        #[serde(default)]
        confirmed_at: Option<String>,
    }

    #[derive(Serialize, Deserialize, Debug, Clone)]
    #[serde(untagged)]
    enum Change {
        Paired {
            protocol: u8,
            operation: String,
            members: Vec<Event>,
            #[serde(default)]
            confirmed_at: Option<String>,
        },
        Single(Event),
    }

    impl Change {
        fn operation(&self) -> &str {
            match self {
                Self::Paired { operation, .. } => operation,
                Self::Single(event) => &event.operation,
            }
        }

        fn members(&self) -> &[Event] {
            match self {
                Self::Paired { members, .. } => members,
                Self::Single(event) => std::slice::from_ref(event),
            }
        }

        fn receipt(&self) -> Result<String> {
            let mut change = self.clone();
            match &mut change {
                Self::Paired { confirmed_at, .. } => *confirmed_at = None,
                Self::Single(event) => event.confirmed_at = None,
            }
            Ok(serde_json::to_string(&change)?)
        }

        fn confirmed(&mut self, at: &str) {
            match self {
                Self::Paired { confirmed_at, .. } => *confirmed_at = Some(at.to_owned()),
                Self::Single(event) => event.confirmed_at = Some(at.to_owned()),
            }
        }
    }

    pub(super) trait Cloud {
        fn exchange(&mut self, request: Value) -> Result<Value>;
    }

    fn field(value: &Value, key: &str) -> Result<String> {
        value[key]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("iCloud 返回缺少 {key}"))
    }

    fn confirm(db: &Connection, event: &Event, force_conflict: bool) -> Result<()> {
        let (kind, id) = event
            .key
            .split_once(':')
            .ok_or_else(|| anyhow!("同步记录缺失账户标识"))?;
        ensure!(
            matches!(kind, "account" | "expense") && event.payload[kind]["id"] == id,
            "同步记录标识不匹配"
        );
        let (version, previous) = db.query_row(
            "SELECT CAST(server_version AS INTEGER),payload_json FROM confirmed_record WHERE entity_type=? AND entity_id=?",
            [kind,id], |r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))
        ).optional()?.unwrap_or((0,"null".into()));
        if event.version <= version {
            return Ok(());
        }
        ensure!(event.version == version + 1, "云端版本不连续，请重新同步");
        let confirmed = event
            .confirmed_at
            .as_deref()
            .ok_or_else(|| anyhow!("缺少云端确认时间"))?;
        let local = db
            .query_row(
                "SELECT payload_json FROM local_operation WHERE operation_id=? AND aggregate_key=?",
                [&event.operation, &event.key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        let payload = event.payload.to_string();
        if let Some(local) = local {
            ensure!(
                serde_json::from_str::<Value>(&local)? == event.payload,
                "同一操作的本机与云端内容不同"
            );
            db.execute(
                "UPDATE local_operation SET state='acknowledged',confirmed_at=?,last_error=NULL WHERE operation_id=?",
                params![confirmed,event.operation]
            )?;
        } else if force_conflict
            || latest_pending(db, &event.key)?.is_some()
            || db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sync_conflict WHERE aggregate_key=? AND state='open')",
                [&event.key],
                |row| row.get::<_, bool>(0),
            )?
        {
            let pending = latest_pending(db, &event.key)?;
            let existing = db
                .query_row(
                    "SELECT id,base_json,local_json FROM sync_conflict WHERE aggregate_key=? AND state='open'",
                    [&event.key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?,r.get::<_, String>(2)?)),
                )
                .optional()?;
            let (base, working) = if let Some((old_id, base, working)) = existing {
                db.execute(
                    "UPDATE sync_conflict SET state='resolved',resolved_at=? WHERE id=?",
                    params![confirmed, old_id],
                )?;
                (base, working)
            } else {
                (previous.clone(), previous)
            };
            let local = pending.map(|p| p.payload.to_string()).unwrap_or(working);
            db.execute(
                "INSERT INTO sync_conflict(id,aggregate_key,base_json,local_json,remote_json,state,created_at)
                 VALUES(?,?,?,?,?,'open',?)",
                params![Uuid::new_v4().to_string(),event.key,base,local,payload,confirmed]
            )?;
            db.execute(
                "UPDATE local_operation SET state='conflict' WHERE aggregate_key=? AND state IN ('pending','sending','failed')",
                [&event.key]
            )?;
        } else {
            crate::apply_remote(db, event.payload.clone(), &event.operation, &event.at)
                .map_err(anyhow::Error::msg)?;
        }
        db.execute(
            "INSERT INTO confirmed_record(entity_type,entity_id,server_version,payload_json,confirmed_at)
             VALUES(?,?,?,?,?) ON CONFLICT(entity_type,entity_id) DO UPDATE SET
             server_version=excluded.server_version,payload_json=excluded.payload_json,confirmed_at=excluded.confirmed_at",
            params![kind,id,event.version.to_string(),payload,confirmed]
        )?;
        set_history_state(db, &event.operation, "confirmed", Some(confirmed))?;
        if kind == "account" {
            db.execute(
                "UPDATE account SET cloud_change_tag=?,last_confirmed_at=?,sync_state=CASE
                 WHEN EXISTS(SELECT 1 FROM sync_conflict WHERE aggregate_key=? AND state='open') THEN 'conflict'
                 WHEN EXISTS(SELECT 1 FROM local_operation WHERE aggregate_key=? AND state IN ('pending','sending','failed')) THEN 'pending'
                 ELSE 'synced' END WHERE id=?",
                params![event.version.to_string(),confirmed,event.key,event.key,id]
            )?;
        }
        Ok(())
    }

    fn metadata(db: &Connection, key: &str) -> Result<Option<String>> {
        Ok(db
            .query_row("SELECT value FROM schema_meta WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn download(db: &mut Connection, cloud: &mut impl Cloud, owner: &str) -> Result<()> {
        let restored = metadata(db, "loan_restore_pending")?.is_some();
        let cursor = if restored {
            String::new()
        } else {
            metadata(db, "cloud_cursor")?.unwrap_or_default()
        };
        let response = cloud.exchange(json!({"action":"pull","owner":owner,"cursor":cursor}))?;
        let next = field(&response, "cursor")?;
        let events = serde_json::from_value::<Vec<Change>>(response["events"].clone())?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if restored {
            ensure!(
                events.is_empty(),
                "iCloud 已有账本，已暂停同步以保护恢复的备份。请先核对云端账本。"
            );
            tx.execute(
                "DELETE FROM schema_meta WHERE key='loan_restore_pending'",
                [],
            )?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS sync_inbox(operation_id TEXT PRIMARY KEY,event TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS sync_conflict_link(left_key TEXT NOT NULL,right_key TEXT NOT NULL,
                 PRIMARY KEY(left_key,right_key));
             CREATE TABLE IF NOT EXISTS sync_applied(operation_id TEXT PRIMARY KEY, receipt TEXT NOT NULL)")?;
        for event in events {
            let existing = tx
                .query_row(
                    "SELECT event FROM sync_inbox WHERE operation_id=?",
                    [event.operation()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(existing) = existing {
                ensure!(
                    serde_json::from_str::<Change>(&existing)?.receipt()? == event.receipt()?,
                    "同一操作的云端内容不同"
                );
            } else {
                tx.execute(
                    "INSERT INTO sync_inbox VALUES(?,?)",
                    params![event.operation(), serde_json::to_string(&event)?],
                )?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO schema_meta(key,value) VALUES('cloud_cursor',?)",
            [next],
        )?;
        tx.commit()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut waiting = {
            let mut statement = tx.prepare("SELECT event FROM sync_inbox ORDER BY rowid")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.map(|row| Ok(serde_json::from_str::<Change>(&row?)?))
                .collect::<Result<Vec<_>>>()?
        };
        loop {
            let count = waiting.len();
            let mut deferred = Vec::new();
            for change in waiting {
                if apply_change(&tx, &change)? {
                    tx.execute(
                        "DELETE FROM sync_inbox WHERE operation_id=?",
                        [change.operation()],
                    )?;
                } else {
                    deferred.push(change);
                }
            }
            waiting = deferred;
            if waiting.len() == count {
                break;
            }
        }
        for conflict in candidates(&tx)? {
            let members = conflict["members"]
                .as_array()
                .cloned()
                .unwrap_or(vec![conflict]);
            for member in members {
                tx.execute(
                    "UPDATE account SET sync_state='conflict' WHERE 'account:' || id=?",
                    [member["key"].as_str()],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO local_sync_status(ledger_id,last_successful_fetch_at) VALUES('main',?)
             ON CONFLICT(ledger_id) DO UPDATE SET last_successful_fetch_at=excluded.last_successful_fetch_at",
            [Utc::now().to_rfc3339()]
        )?;
        tx.commit()?;
        Ok(())
    }

    fn apply_change(db: &Connection, change: &Change) -> Result<bool> {
        let members = change.members();
        if let Change::Paired {
            protocol,
            operation,
            confirmed_at,
            ..
        } = change
        {
            ensure!(
                *protocol == 1
                    && members.len() >= 2
                    && members
                        .iter()
                        .map(|e| &e.key)
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == members.len()
                    && members.iter().enumerate().all(|(index, event)| {
                        if index == 0 {
                            event.operation == *operation
                        } else {
                            event.operation == format!("{operation}#{index}")
                        }
                    })
                    && confirmed_at.is_some(),
                "无法识别整笔同步记录"
            );
        }
        let receipt = change.receipt()?;
        if let Some(existing) = db
            .query_row(
                "SELECT receipt FROM sync_applied WHERE operation_id=?",
                [change.operation()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            ensure!(existing == receipt, "同一操作的云端内容不同");
            return Ok(true);
        }
        let mut duplicate = 0;
        let mut gap = false;
        for event in members {
            let version = db.query_row(
                "SELECT CAST(server_version AS INTEGER) FROM confirmed_record WHERE entity_type || ':' || entity_id=?",
                [&event.key], |row| row.get::<_, i64>(0),
            ).optional()?.unwrap_or(0);
            duplicate += usize::from(event.version <= version);
            gap |= event.version > version + 1;
        }
        if duplicate == members.len() {
            ensure!(members.len() == 1, "整笔同步回执缺失");
            return Ok(true);
        }
        ensure!(duplicate == 0, "整笔同步版本不一致");
        if gap {
            return Ok(false);
        }
        let mut remote_conflict = false;
        if members.len() > 1 {
            for event in members {
                let local: bool = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_operation WHERE operation_id=? AND aggregate_key=?)",
                    [&event.operation, &event.key], |row| row.get(0),
                )?;
                remote_conflict |= !local && (latest_pending(db, &event.key)?.is_some()
                    || db.query_row("SELECT EXISTS(SELECT 1 FROM sync_conflict WHERE aggregate_key=? AND state='open')",
                        [&event.key], |row| row.get(0))?);
            }
            if remote_conflict {
                for member in &members[1..] {
                    db.execute(
                        "INSERT OR IGNORE INTO sync_conflict_link VALUES(?,?)",
                        [&members[0].key, &member.key],
                    )?;
                }
            }
        }
        for event in members {
            let mut event = event.clone();
            if let Change::Paired { confirmed_at, .. } = change {
                event.confirmed_at.clone_from(confirmed_at);
            }
            confirm(db, &event, remote_conflict)?;
        }
        db.execute(
            "INSERT INTO sync_applied VALUES(?,?)",
            params![change.operation(), receipt],
        )?;
        Ok(true)
    }

    fn next_upload(db: &Connection) -> Result<Option<Change>> {
        let mut statement = db.prepare(
            "WITH ready AS (
                SELECT o.aggregate_key,o.operation_id,o.payload_json,o.recorded_at,o.sequence,
                       COALESCE(CAST(c.server_version AS INTEGER),0) AS base,m.group_id
                FROM local_operation o LEFT JOIN operation_member m ON m.operation_id=o.operation_id
                LEFT JOIN confirmed_record c ON c.entity_type || ':' || c.entity_id=o.aggregate_key
                WHERE o.state IN('pending','sending','failed','conflict')
                AND NOT EXISTS(SELECT 1 FROM sync_conflict WHERE aggregate_key=o.aggregate_key AND state='open')
                AND NOT EXISTS(SELECT 1 FROM local_operation p WHERE p.operation_id=o.depends_on
                               AND p.state IN('pending','sending','failed','conflict'))
                AND NOT EXISTS(SELECT 1 FROM sync_inbox WHERE
                    EXISTS (SELECT 1 FROM json_each(json_extract(event,'$.members')) WHERE
                        json_extract(value,'$.key')=o.aggregate_key)
                    OR json_extract(event,'$.key')=o.aggregate_key)
             ), ready_groups AS (
                SELECT group_id,COUNT(*) AS member_count FROM ready
                WHERE group_id IS NOT NULL GROUP BY group_id
             ), first_upload AS (
                SELECT r.operation_id,r.group_id FROM ready r LEFT JOIN ready_groups g ON g.group_id=r.group_id
                WHERE r.group_id IS NULL OR (g.member_count>=2 AND g.member_count=(
                    SELECT COUNT(*) FROM operation_member WHERE group_id=g.group_id
                ))
                ORDER BY sequence LIMIT 1
             )
             SELECT r.aggregate_key,r.operation_id,r.payload_json,r.recorded_at,r.base,r.group_id
             FROM ready r JOIN first_upload p ON r.operation_id=p.operation_id OR r.group_id=p.group_id
             ORDER BY r.sequence"
        )?;
        let mut rows = statement.query([])?;
        let mut members = Vec::new();
        let mut group: Option<String> = None;
        while let Some(row) = rows.next()? {
            members.push(Event {
                key: row.get(0)?,
                operation: row.get(1)?,
                payload: serde_json::from_str(&row.get::<_, String>(2)?)?,
                at: row.get(3)?,
                version: row.get::<_, i64>(4)? + 1,
                confirmed_at: None,
            });
            group = row.get(5)?;
        }
        if let Some(operation) = group {
            for member in &members {
                let (base, predecessor, receipt) = db.query_row(
                    "SELECT COALESCE(CAST(o.base_cloud_version AS INTEGER),0),o.depends_on,a.receipt
                     FROM local_operation o LEFT JOIN operation_member p ON p.operation_id=o.depends_on
                     LEFT JOIN sync_applied a ON a.operation_id=COALESCE(p.group_id,o.depends_on)
                     WHERE o.operation_id=?",
                    [&member.operation],
                    |row| Ok((row.get::<_,i64>(0)?,row.get::<_,Option<String>>(1)?,row.get::<_,Option<String>>(2)?)),
                )?;
                let expected_base = match (predecessor, receipt) {
                    (None, _) => base,
                    (Some(predecessor), Some(receipt)) => {
                        let accepted: Change = serde_json::from_str(&receipt)?;
                        accepted
                            .members()
                            .iter()
                            .find(|event| event.operation == predecessor && event.key == member.key)
                            .map(|event| event.version)
                            .ok_or_else(|| anyhow!("前序确认记录缺少账户版本"))?
                    }
                    // Acknowledgements from the earlier single-account protocol have no saved receipt.
                    (Some(_), None) => member.version - 1,
                };
                ensure!(
                    expected_base + 1 == member.version,
                    "整笔同步基准版本已变化，请重新核对"
                );
            }
            return Ok(Some(Change::Paired {
                protocol: 1,
                operation,
                members,
                confirmed_at: None,
            }));
        }
        Ok(members.pop().map(Change::Single))
    }

    pub(super) fn synchronize(db: &mut Connection, cloud: &mut impl Cloud) -> Result<()> {
        let owner = field(&cloud.exchange(json!({"action":"identity"}))?, "owner")?;
        db.execute(
            "INSERT OR IGNORE INTO schema_meta(key,value) VALUES('cloud_owner',?)",
            [&owner],
        )?;
        ensure!(
            metadata(db, "cloud_owner")?.as_ref() == Some(&owner),
            "iCloud 账户已切换，已暂停同步"
        );
        download(db, cloud, &owner)?;
        while let Some(mut event) = next_upload(db)? {
            let reply = cloud.exchange(json!({"action":"push","owner":owner,"event":event}))?;
            if reply["changed"] == true {
                download(db, cloud, &owner)?;
                ensure!(
                    next_upload(db)?.as_ref().map(Change::operation) != Some(event.operation()),
                    "云端版本已变化，等待更新"
                );
                continue;
            }
            let at = field(&reply, "confirmed_at")?;
            event.confirmed(&at);
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure!(apply_change(&tx, &event)?, "缺少整笔同步前序版本");
            tx.execute(
                "UPDATE local_sync_status SET last_successful_push_at=? WHERE ledger_id='main'",
                [at],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    #[cfg(all(feature = "cloudkit", target_vendor = "apple"))]
    pub(super) struct Apple;

    #[cfg(all(feature = "cloudkit", target_vendor = "apple"))]
    impl Cloud for Apple {
        fn exchange(&mut self, request: Value) -> Result<Value> {
            use std::ffi::{c_char, CStr, CString};
            extern "C" {
                fn plutus_cloud_request(json: *const c_char) -> *mut c_char;
                fn free(ptr: *mut std::ffi::c_void);
            }
            let input = CString::new(request.to_string())?;
            // The Objective-C bridge consumes input synchronously and returns
            // a strdup buffer, or NULL on timeout. Copy before freeing it.
            let bytes = unsafe {
                let response = plutus_cloud_request(input.as_ptr());
                ensure!(!response.is_null(), "iCloud 暂不可用，请稍后重试");
                let result = CStr::from_ptr(response).to_bytes().to_vec();
                free(response.cast());
                result
            };
            let response: Value = serde_json::from_slice(&bytes)?;
            if let Some(error) = response["error"].as_str() {
                anyhow::bail!("{error}");
            }
            Ok(response)
        }
    }
}

pub fn run(db: &mut Connection) -> Result<(), String> {
    #[cfg(all(feature = "cloudkit", target_vendor = "apple"))]
    {
        engine::synchronize(db, &mut engine::Apple).map_err(|e| e.to_string())
    }
    #[cfg(not(all(feature = "cloudkit", target_vendor = "apple")))]
    {
        let _ = db;
        Err("此构建仅使用本机账本，iCloud 需要签名与授权。".into())
    }
}

struct Pending {
    sequence: i64,
    payload: Value,
    at: String,
}

fn latest_pending(db: &Connection, key: &str) -> Result<Option<Pending>> {
    let row = db
        .query_row(
            "SELECT sequence,payload_json,recorded_at FROM local_operation
         WHERE aggregate_key=? AND state IN ('pending','sending','failed','conflict')
         ORDER BY sequence DESC LIMIT 1",
            [key],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?)),
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some((sequence, text, at)) => Ok(Some(Pending {
            sequence,
            payload: serde_json::from_str(&text)?,
            at,
        })),
    }
}

fn set_history_state(db: &Connection, op: &str, state: &str, at: Option<&str>) -> Result<()> {
    for table in ["balance_change", "account_change"] {
        db.execute(
            &format!("UPDATE {table} SET state=?,confirmed_at=? WHERE operation_id=?"),
            params![state, at, op],
        )?;
    }
    Ok(())
}

fn candidates(db: &Connection) -> Result<Vec<Value>> {
    use std::collections::BTreeSet;

    // Older local databases may be opened before any cloud session has initialized the link table.
    let has_links: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='sync_conflict_link')",
        [],
        |row| row.get(0),
    )?;
    let mut links = db
        .prepare(
            "SELECT DISTINCT a.aggregate_key,b.aggregate_key FROM operation_member a
         JOIN operation_member b ON a.group_id=b.group_id AND a.operation_id<>b.operation_id
         JOIN local_operation o ON o.operation_id=a.operation_id
         WHERE o.state IN ('pending','sending','failed','conflict')",
        )?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if has_links {
        links.extend(
            db.prepare("SELECT left_key,right_key FROM sync_conflict_link")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
    }
    let mut query = db.prepare(
        "SELECT aggregate_key FROM sync_conflict WHERE state='open' ORDER BY created_at",
    )?;
    let keys = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for key in keys {
        if seen.contains(&key) {
            continue;
        }
        let mut component = BTreeSet::from([key]);
        loop {
            let count = component.len();
            for (left, right) in &links {
                if component.contains(left) || component.contains(right) {
                    component.insert(left.clone());
                    component.insert(right.clone());
                }
            }
            if count == component.len() {
                break;
            }
        }
        let mut ids = vec![];
        let mut members = vec![];
        for key in &component {
            seen.insert(key.clone());
            let conflict = db
                .query_row(
                    "SELECT id,base_json,local_json,remote_json,created_at FROM sync_conflict
                 WHERE aggregate_key=? AND state='open'",
                    [&key],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()?;
            let current = db.query_row(
                "SELECT payload_json,confirmed_at,server_version FROM confirmed_record WHERE entity_type || ':' || entity_id=?",
                [&key], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?)),
            ).optional()?.unwrap_or(("null".into(),String::new(),String::new()));
            let (id, base, saved_local, remote, remote_at) = conflict.unwrap_or_else(|| {
                (
                    key.clone(),
                    current.0.clone(),
                    current.0.clone(),
                    current.0,
                    current.1,
                )
            });
            let pending = latest_pending(db, key)?;
            ids.push(format!(
                "{id}:{}:{}",
                current.2,
                pending.as_ref().map_or(0, |p| p.sequence)
            ));
            let (local, local_at) = match pending {
                Some(pending) => (pending.payload, pending.at),
                None => (serde_json::from_str(&saved_local)?, remote_at.clone()),
            };
            members.push(json!({
                "key":key, "base":serde_json::from_str::<Value>(&base)?,
                "local":local,"remote":serde_json::from_str::<Value>(&remote)?,
                "local_at":local_at,"remote_at":remote_at
            }));
        }
        let mut candidate = members[0].clone();
        candidate["id"] = json!(ids.join("|"));
        if members.len() > 1 {
            candidate["members"] = json!(members);
            candidate["queue"] = json!(conflict_queue(db, &component)?);
        }
        result.push(candidate);
    }
    Ok(result)
}

fn conflict_queue(
    db: &Connection,
    component: &std::collections::BTreeSet<String>,
) -> Result<Vec<Value>> {
    let mut statement = db.prepare(
        "SELECT o.aggregate_key,COALESCE(m.group_id,o.operation_id),o.payload_json,o.recorded_at,
                h.details_json
         FROM local_operation o LEFT JOIN operation_member m ON m.operation_id=o.operation_id
         LEFT JOIN account_change h ON h.operation_id=o.operation_id
         WHERE o.state IN ('pending','sending','failed','conflict') ORDER BY o.sequence",
    )?;
    let mut rows = statement.query([])?;
    let mut queue: Vec<Value> = Vec::new();
    let mut indices = std::collections::HashMap::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if !component.contains(&key) {
            continue;
        }
        let group: String = row.get(1)?;
        let at: String = row.get(3)?;
        let index = *indices.entry(group.clone()).or_insert_with(|| {
            queue.push(json!({"id":group,"at":at,"changes":[]}));
            queue.len() - 1
        });
        let local: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let original = row
            .get::<_, Option<String>>(4)?
            .map(|text| serde_json::from_str::<Value>(&text))
            .transpose()?;
        let before = original
            .as_ref()
            .and_then(|change| change.get("before"))
            .filter(|before| !before.is_null())
            .map(|before| json!({"account":before}));
        queue[index]["changes"]
            .as_array_mut()
            .expect("queue changes")
            .push(json!({"key":key,"before":before,"after":local}));
    }
    Ok(queue)
}

pub fn conflicts(db: &Connection) -> Result<Value, String> {
    candidates(db).map(Value::Array).map_err(|e| e.to_string())
}

pub fn resolve(db: &mut Connection, id: &str, choice: &str) -> Result<(), String> {
    resolve_current(db, id, choice).map_err(|e| e.to_string())
}

fn resolve_current(db: &mut Connection, id: &str, choice: &str) -> Result<()> {
    ensure!(
        matches!(choice, "local" | "remote"),
        "请选择本机或另一设备记录"
    );
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let conflict = candidates(&tx)?
        .into_iter()
        .find(|c| c["id"] == id)
        .ok_or_else(|| anyhow!("候选记录已变化，请重新核对"))?;
    let members = conflict["members"]
        .as_array()
        .cloned()
        .unwrap_or(vec![conflict]);
    let group = Uuid::new_v4().to_string();
    let at = chrono::Utc::now().to_rfc3339();
    for (index, member) in members.iter().enumerate() {
        let operation = if index == 0 {
            group.clone()
        } else {
            format!("{group}#{index}")
        };
        resolve_member(&tx, member, choice, &operation, &at)?;
        if members.len() > 1 {
            tx.execute(
                "INSERT INTO operation_member(group_id,operation_id,aggregate_key) VALUES(?,?,?)",
                params![group, operation, member["key"].as_str()],
            )?;
            tx.execute(
                "DELETE FROM sync_conflict_link WHERE left_key=?1 OR right_key=?1",
                [member["key"].as_str()],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn resolve_member(
    tx: &Connection,
    conflict: &Value,
    choice: &str,
    operation: &str,
    at: &str,
) -> Result<()> {
    let key = conflict["key"]
        .as_str()
        .ok_or_else(|| anyhow!("无效记录标识"))?;
    let mut payload = conflict[choice].clone();
    let (kind, entity) = key.split_once(':').ok_or_else(|| anyhow!("无效记录标识"))?;
    let revision = conflict["local"][kind]["revision"]
        .as_i64()
        .ok_or_else(|| anyhow!("本地版本缺失"))?;
    payload[kind]["revision"] = json!(revision + 1);
    if kind == "account" {
        payload["reason"] = json!(if choice == "local" {
            "冲突核对 · 采用本机"
        } else {
            "冲突核对 · 采用另一设备"
        });
    }
    let old_operations = {
        let mut statement=tx.prepare(
            "SELECT operation_id FROM local_operation WHERE aggregate_key=? AND state IN ('pending','sending','failed','conflict')"
        )?;
        let ids = statement
            .query_map([key], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids
    };
    for previous in old_operations {
        tx.execute(
            "UPDATE local_operation SET state='superseded' WHERE operation_id=?",
            [&previous],
        )?;
        set_history_state(tx, &previous, "superseded", None)?;
    }
    crate::apply_remote(tx, payload.clone(), operation, at).map_err(anyhow::Error::msg)?;
    set_history_state(tx, operation, "pending", None)?;
    tx.execute(
        "INSERT INTO local_operation(operation_id,aggregate_key,base_cloud_version,payload_json,state,recorded_at,sequence)
         VALUES(?1,?2,(SELECT server_version FROM confirmed_record WHERE entity_type=?5 AND entity_id=?6),
            ?3,'pending',?4,(SELECT COALESCE(MAX(sequence),0)+1 FROM local_operation))",
        params![operation,key,payload.to_string(),at,kind,entity]
    ).and_then(|rows|if rows==1 {Ok(())}else{Err(rusqlite::Error::QueryReturnedNoRows)})?;
    tx.execute("UPDATE sync_conflict SET state='resolved',resolution_operation_id=?,resolved_at=? WHERE state='open' AND aggregate_key=?",
        params![operation,at,key])?;
    if kind == "account" {
        tx.execute(
            "UPDATE account SET sync_state='pending' WHERE id=?",
            [entity],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::engine::{synchronize, Cloud};
    use super::*;
    use crate::{save, snapshot};
    use std::path::Path;

    #[derive(Default)]
    struct Replica {
        owner: String,
        events: Vec<Value>,
        lose_reply: bool,
    }

    impl Replica {
        fn members(event: &Value) -> &[Value] {
            match event["members"].as_array() {
                Some(members) => members,
                None => std::slice::from_ref(event),
            }
        }

        fn new() -> Self {
            Self {
                owner: "owner-a".into(),
                ..Self::default()
            }
        }
    }
    impl Cloud for Replica {
        fn exchange(&mut self, request: Value) -> Result<Value> {
            match request["action"].as_str().unwrap() {
                "identity" => Ok(json!({"owner":self.owner})),
                "pull" => {
                    let offset = request["cursor"].as_str().unwrap().parse().unwrap_or(0);
                    Ok(
                        json!({"cursor":self.events.len().to_string(),"events":&self.events[offset..]}),
                    )
                }
                "push" => {
                    let mut event = request["event"].clone();
                    let existing = self
                        .events
                        .iter()
                        .flat_map(Self::members)
                        .collect::<Vec<_>>();
                    for member in Self::members(&event) {
                        let version = existing
                            .iter()
                            .filter(|e| e["key"] == member["key"])
                            .count();
                        if member["version"] != version + 1 {
                            return Ok(json!({"changed":true}));
                        }
                    }
                    event["confirmed_at"] = json!(chrono::Utc::now().to_rfc3339());
                    self.events.push(event.clone());
                    if std::mem::take(&mut self.lose_reply) {
                        anyhow::bail!("timeout after save");
                    }
                    Ok(json!({"confirmed_at":event["confirmed_at"]}))
                }
                _ => unreachable!(),
            }
        }
    }
    fn database() -> Connection {
        crate::open(Path::new(":memory:")).unwrap()
    }
    fn update(db: &mut Connection, id: &str, balance: i64) {
        let data = snapshot(db).unwrap();
        let mut account=data["accounts"].as_array().unwrap().iter().find(|a|a["id"]==id).cloned().unwrap_or_else(||json!({
            "id":id,"revision":0,"name":id,"category":"liquid","subtype":"网络帐户",
            "note":"","institution":"","checked_at":null,"mode":"simple","cash":null,"archived":false,
            "deposits":[],"holdings":[]
        }));
        account["balance"] = json!(balance);
        save(
            db,
            json!([{"account":account,"checked":true,"reason":"核对余额"}]),
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    }
    fn balance(db: &Connection, id: &str) -> i64 {
        snapshot(db).unwrap()["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .unwrap()["balance"]
            .as_i64()
            .unwrap()
    }
    fn paired_update(db: &mut Connection, first: (&str, i64), second: (&str, i64)) {
        let data = snapshot(db).unwrap();
        let group = Uuid::new_v4().to_string();
        let edits: Vec<_> = [first, second]
            .into_iter()
            .map(|(id, balance)| {
                let mut account = data["accounts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|a| a["id"] == id)
                    .unwrap()
                    .clone();
                account["balance"] = json!(balance);
                json!({"account":account,"checked":true,"reason":"整笔核对"})
            })
            .collect();
        save(db, json!(edits), &group).unwrap();
        for (index, (id, _)) in [first, second].into_iter().enumerate() {
            let operation = if index == 0 {
                group.clone()
            } else {
                format!("{group}#{index}")
            };
            db.execute(
                "INSERT INTO operation_member VALUES(?,?,?)",
                params![group, operation, format!("account:{id}")],
            )
            .unwrap();
        }
    }

    #[test]
    fn pair_is_one_cloud_record_and_recovers_after_a_lost_reply() {
        let mut writer = database();
        let mut reader = database();
        let mut cloud = Replica::new();
        update(&mut writer, "loan", 100);
        update(&mut writer, "card", 200);
        synchronize(&mut writer, &mut cloud).unwrap();
        paired_update(&mut writer, ("loan", 90), ("card", 189));
        cloud.lose_reply = true;
        assert!(synchronize(&mut writer, &mut cloud).is_err());
        assert_eq!(cloud.events.len(), 3);
        assert_eq!(Replica::members(&cloud.events[2]).len(), 2);
        assert!(serde_json::from_value::<super::engine::Event>(cloud.events[2].clone()).is_err());
        synchronize(&mut reader, &mut cloud).unwrap();
        assert_eq!(
            (balance(&reader, "loan"), balance(&reader, "card")),
            (90, 189)
        );
        synchronize(&mut writer, &mut cloud).unwrap();
        assert_eq!(snapshot(&writer).unwrap()["pending"], 0);
        assert_eq!(cloud.events.len(), 3);
    }

    #[test]
    fn paired_record_waits_for_a_predecessor_from_the_next_pull() {
        let mut writer = database();
        let mut reader = database();
        let mut cloud = Replica::new();
        update(&mut writer, "loan", 100);
        update(&mut writer, "card", 200);
        synchronize(&mut writer, &mut cloud).unwrap();
        synchronize(&mut reader, &mut cloud).unwrap();
        update(&mut writer, "card", 230);
        paired_update(&mut writer, ("loan", 90), ("card", 219));
        synchronize(&mut writer, &mut cloud).unwrap();
        let pair = cloud.events.pop().unwrap();
        let earlier_card = cloud.events.pop().unwrap();
        cloud.events.push(pair);
        synchronize(&mut reader, &mut cloud).unwrap();
        assert_eq!(
            (balance(&reader, "loan"), balance(&reader, "card")),
            (100, 200)
        );
        cloud.events.push(earlier_card);
        synchronize(&mut reader, &mut cloud).unwrap();
        assert_eq!(
            (balance(&reader, "loan"), balance(&reader, "card")),
            (90, 219)
        );
    }

    #[test]
    fn incoming_pair_preserves_both_working_values_during_a_card_conflict() {
        let mut phone = database();
        let mut mac = database();
        let mut cloud = Replica::new();
        update(&mut phone, "loan", 100);
        update(&mut phone, "card", 200);
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        update(&mut phone, "card", 230);
        paired_update(&mut mac, ("loan", 90), ("card", 189));
        synchronize(&mut mac, &mut cloud).unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        assert_eq!(
            (balance(&phone, "loan"), balance(&phone, "card")),
            (100, 230)
        );
        let candidate = &conflicts(&phone).unwrap()[0];
        resolve(&mut phone, candidate["id"].as_str().unwrap(), "remote").unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        assert_eq!(
            (balance(&phone, "loan"), balance(&phone, "card")),
            (90, 189)
        );
    }

    #[test]
    fn card_conflict_keeps_pair_together_and_allows_unrelated_upload() {
        let mut phone = database();
        let mut mac = database();
        let mut cloud = Replica::new();
        update(&mut phone, "loan", 100);
        update(&mut phone, "card", 200);
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        paired_update(&mut phone, ("loan", 90), ("card", 189));
        update(&mut phone, "unrelated", 50);
        update(&mut mac, "card", 230);
        synchronize(&mut mac, &mut cloud).unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        assert_eq!(
            (
                balance(&mac, "loan"),
                balance(&mac, "card"),
                balance(&mac, "unrelated")
            ),
            (100, 230, 50)
        );
        assert_eq!(
            (balance(&phone, "loan"), balance(&phone, "card")),
            (90, 189)
        );
        let conflict = &conflicts(&phone).unwrap()[0];
        assert_eq!(conflict["members"].as_array().unwrap().len(), 2);
        resolve(&mut phone, conflict["id"].as_str().unwrap(), "remote").unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        assert_eq!(
            (balance(&phone, "loan"), balance(&phone, "card")),
            (100, 230)
        );
        assert_eq!(Replica::members(cloud.events.last().unwrap()).len(), 2);
    }

    #[test]
    fn lost_receipt_and_reset_cursor_do_not_duplicate_history() {
        let mut db = database();
        let mut cloud = Replica::new();
        update(&mut db, "test", 100);
        update(&mut db, "test", 200);
        cloud.lose_reply = true;
        assert!(synchronize(&mut db, &mut cloud).is_err());
        assert_eq!(snapshot(&db).unwrap()["pending"], 2);
        synchronize(&mut db, &mut cloud).unwrap();
        assert_eq!(snapshot(&db).unwrap()["pending"], 0);
        assert_eq!(cloud.events.len(), 2);
        let mut other = database();
        synchronize(&mut other, &mut cloud).unwrap();
        other
            .execute("DELETE FROM schema_meta WHERE key='cloud_cursor'", [])
            .unwrap();
        synchronize(&mut other, &mut cloud).unwrap();
        assert_eq!(balance(&other, "test"), 200);
        assert_eq!(
            snapshot(&other).unwrap()["history"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    #[test]
    fn conflict_preserves_both_branches_and_rejects_stale_decisions() {
        let mut phone = database();
        let mut mac = database();
        let mut cloud = Replica::new();
        update(&mut phone, "bank", 10000);
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        update(&mut mac, "bank", 9000);
        update(&mut phone, "bank", 12000);
        update(&mut phone, "cash", 5500);
        synchronize(&mut mac, &mut cloud).unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        assert_eq!(balance(&mac, "cash"), 5500);
        assert_eq!(balance(&phone, "bank"), 12000);
        let first = conflicts(&phone).unwrap()[0].clone();
        assert_eq!(first["base"]["account"]["balance"], 10000);
        assert_eq!(first["remote"]["account"]["balance"], 9000);
        update(&mut phone, "bank", 12500);
        assert!(resolve(&mut phone, first["id"].as_str().unwrap(), "local").is_err());
        let second = conflicts(&phone).unwrap()[0].clone();
        update(&mut mac, "bank", 9100);
        synchronize(&mut mac, &mut cloud).unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        assert!(resolve(&mut phone, second["id"].as_str().unwrap(), "remote").is_err());
        let current = conflicts(&phone).unwrap()[0].clone();
        assert_eq!(current["base"]["account"]["balance"], 10000);
        assert_eq!(current["local"]["account"]["balance"], 12500);
        assert_eq!(current["remote"]["account"]["balance"], 9100);
        resolve(&mut phone, current["id"].as_str().unwrap(), "local").unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        assert_eq!(balance(&mac, "bank"), 12500);
        assert_eq!(balance(&phone, "bank"), 12500);
        assert_eq!(conflicts(&phone).unwrap(), json!([]));
        assert_eq!(snapshot(&phone).unwrap()["pending"], 0);
    }
    #[test]
    fn shared_card_conflict_exposes_each_queued_payment_in_order() {
        let mut phone = database();
        let mut mac = database();
        let mut cloud = Replica::new();
        update(&mut phone, "mortgage", 100);
        update(&mut phone, "auto", 100);
        update(&mut phone, "card", 300);
        synchronize(&mut phone, &mut cloud).unwrap();
        synchronize(&mut mac, &mut cloud).unwrap();
        paired_update(&mut phone, ("mortgage", 90), ("card", 289));
        paired_update(&mut phone, ("auto", 80), ("card", 267));
        update(&mut mac, "card", 350);
        synchronize(&mut mac, &mut cloud).unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        let candidate = &conflicts(&phone).unwrap()[0];
        assert_eq!(candidate["members"].as_array().unwrap().len(), 3);
        assert_eq!(candidate["queue"].as_array().unwrap().len(), 2);
        assert_eq!(
            candidate["queue"][0]["changes"][1]["after"]["account"]["balance"],
            289
        );
        assert_eq!(
            candidate["queue"][1]["changes"][1]["before"]["account"]["balance"],
            289
        );
        assert_eq!(
            candidate["queue"][1]["changes"][1]["after"]["account"]["balance"],
            267
        );
        resolve(&mut phone, candidate["id"].as_str().unwrap(), "remote").unwrap();
        synchronize(&mut phone, &mut cloud).unwrap();
        assert_eq!(
            (
                balance(&phone, "mortgage"),
                balance(&phone, "auto"),
                balance(&phone, "card")
            ),
            (100, 100, 350)
        );
        assert_eq!(Replica::members(cloud.events.last().unwrap()).len(), 3);
    }

    #[test]
    fn switching_icloud_accounts_blocks_uploads() {
        let mut db = database();
        let mut cloud = Replica::new();
        synchronize(&mut db, &mut cloud).unwrap();
        update(&mut db, "test", 100);
        cloud.owner = "owner-b".into();
        assert!(synchronize(&mut db, &mut cloud).is_err());
        assert!(cloud.events.is_empty());
        assert_eq!(snapshot(&db).unwrap()["pending"], 1);
    }

    #[test]
    fn restored_backup_cannot_merge_into_existing_cloud_ledger() {
        let mut cloud = Replica::new();
        let mut source = database();
        update(&mut source, "existing", 100);
        synchronize(&mut source, &mut cloud).unwrap();
        let mut restored = database();
        update(&mut restored, "backup", 200);
        restored.execute_batch("INSERT INTO schema_meta(key,value) VALUES('loan_restore_pending','1'),('cloud_cursor','1')").unwrap();
        let before = snapshot(&restored).unwrap();
        for _ in 0..2 {
            assert!(synchronize(&mut restored, &mut cloud)
                .unwrap_err()
                .to_string()
                .contains("已有账本"));
            assert_eq!(cloud.events.len(), 1);
            assert_eq!(snapshot(&restored).unwrap(), before);
        }
        let mut empty = Replica::new();
        synchronize(&mut restored, &mut empty).unwrap();
        assert_eq!(empty.events.len(), 1);
    }
}
