//! One CloudKit head per aggregate. Sequence numbers are scoped to each head.
//! The private zone also contains immutable operation receipts, so every device
//! can rebuild its history after a cursor reset without replaying a balance delta.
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

    fn confirm(db: &Connection, event: &Event) -> Result<()> {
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
        } else if let Some(pending) = latest_pending(db, &event.key)? {
            let existing = db
                .query_row(
                    "SELECT id,base_json FROM sync_conflict WHERE aggregate_key=? AND state='open'",
                    [&event.key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let base = if let Some((old_id, base)) = existing {
                db.execute(
                    "UPDATE sync_conflict SET state='resolved',resolved_at=? WHERE id=?",
                    params![confirmed, old_id],
                )?;
                base
            } else {
                previous
            };
            db.execute(
                "INSERT INTO sync_conflict(id,aggregate_key,base_json,local_json,remote_json,state,created_at)
                 VALUES(?,?,?,?,?,'open',?)",
                params![Uuid::new_v4().to_string(),event.key,base,pending.payload.to_string(),payload,confirmed]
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
        let cursor = metadata(db, "cloud_cursor")?.unwrap_or_default();
        let response = cloud.exchange(json!({"action":"pull","owner":owner,"cursor":cursor}))?;
        let next = field(&response, "cursor")?;
        let mut events = serde_json::from_value::<Vec<Event>>(response["events"].clone())?;
        events.sort_by_key(|e| e.version);
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for event in events {
            confirm(&tx, &event)?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO schema_meta(key,value) VALUES('cloud_cursor',?)",
            [next],
        )?;
        tx.execute(
            "INSERT INTO local_sync_status(ledger_id,last_successful_fetch_at) VALUES('main',?)
             ON CONFLICT(ledger_id) DO UPDATE SET last_successful_fetch_at=excluded.last_successful_fetch_at",
            [Utc::now().to_rfc3339()]
        )?;
        tx.commit()?;
        Ok(())
    }

    fn next_upload(db: &Connection) -> Result<Option<Event>> {
        let row=db.query_row(
            "SELECT o.aggregate_key,o.operation_id,o.payload_json,o.recorded_at,COALESCE(CAST(c.server_version AS INTEGER),0)
             FROM local_operation o LEFT JOIN confirmed_record c ON c.entity_type || ':' || c.entity_id=o.aggregate_key
             WHERE o.state IN('pending','sending','failed','conflict')
             AND NOT EXISTS(SELECT 1 FROM sync_conflict WHERE aggregate_key=o.aggregate_key AND state='open')
             ORDER BY o.sequence LIMIT 1",[],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get(3)?,r.get::<_,i64>(4)?))
        ).optional()?;
        match row {
            None => Ok(None),
            Some((key, operation, json, at, base)) => Ok(Some(Event {
                key,
                operation,
                at,
                version: base + 1,
                payload: serde_json::from_str(&json)?,
                confirmed_at: None,
            })),
        }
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
                    next_upload(db)?.as_ref().map(|p| &p.operation) != Some(&event.operation),
                    "云端版本已变化，等待更新"
                );
                continue;
            }
            event.confirmed_at = Some(field(&reply, "confirmed_at")?);
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            confirm(&tx, &event)?;
            tx.execute(
                "UPDATE local_sync_status SET last_successful_push_at=? WHERE ledger_id='main'",
                [event.confirmed_at],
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
    let mut query=db.prepare("SELECT id,aggregate_key,base_json,remote_json,created_at FROM sync_conflict WHERE state='open' ORDER BY created_at")?;
    let mut rows = query.query([])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let key: String = row.get(1)?;
        let conflict_id: String = row.get(0)?;
        let local = latest_pending(db, &key)?.ok_or_else(|| anyhow!("冲突缺少本机记录"))?;
        let base: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let remote: Value = serde_json::from_str(&row.get::<_, String>(3)?)?;
        result.push(json!({
            "id":format!("{}:{}",conflict_id,local.sequence),
            "key":key, "base":base, "local":local.payload, "remote":remote,
            "local_at":local.at, "remote_at":row.get::<_,String>(4)?
        }));
    }
    Ok(result)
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
    let key = conflict["key"]
        .as_str()
        .ok_or_else(|| anyhow!("无效记录标识"))?;
    let mut payload = conflict[choice].clone();
    let operation = Uuid::new_v4().to_string();
    let at = chrono::Utc::now().to_rfc3339();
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
        set_history_state(&tx, &previous, "superseded", None)?;
    }
    crate::apply_remote(&tx, payload.clone(), &operation, &at).map_err(anyhow::Error::msg)?;
    set_history_state(&tx, &operation, "pending", None)?;
    tx.execute(
        "INSERT INTO local_operation(operation_id,aggregate_key,base_cloud_version,payload_json,state,recorded_at,sequence)
         SELECT ?,?,server_version,?,'pending',?,(SELECT COALESCE(MAX(sequence),0)+1 FROM local_operation)
         FROM confirmed_record WHERE entity_type=? AND entity_id=?",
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
    tx.commit()?;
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
                    let version = self
                        .events
                        .iter()
                        .filter(|e| e["key"] == event["key"])
                        .count();
                    if event["version"] != version + 1 {
                        return Ok(json!({"changed":true}));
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
}
