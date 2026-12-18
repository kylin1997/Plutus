use crate::{
    accounts,
    model::{valid_amount, valid_id, valid_name, Settlement},
    read, Account,
};
use anyhow::{ensure, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write;

pub fn export(db: &Connection, format: &str) -> Result<Vec<u8>, String> {
    export_snapshot(db, format).map_err(|e| e.to_string())
}

fn export_snapshot(db: &Connection, format: &str) -> Result<Vec<u8>> {
    let _snapshot = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()?;
    if format == "csv" {
        let mut csv = String::new();
        for a in accounts(db)?.into_iter().filter(|a| !a.archived) {
            let mut name = a.name;
            if name.trim_start().starts_with(['=', '+', '-', '@']) {
                name.insert(0, '\'');
            }
            if name.contains([',', '"', '\r', '\n']) {
                name = format!("\"{}\"", name.replace('"', "\"\""));
            }
            write!(
                csv,
                "{},{},{},{}.{:02}\r\n",
                name,
                a.category,
                a.subtype,
                a.balance / 100,
                a.balance % 100
            )?;
        }
        return Ok(csv.into_bytes());
    }
    ensure!(format == "json", "不支持的导出格式");
    let mut ledger = read::snapshot(db)?;
    if let Some(data) = ledger.as_object_mut() {
        data.remove("deleted_expenses");
        data.remove("schedules");
        data.remove("loan_months");
        data.remove("loan_replacements");
    }
    let conflicts: i64 = db.query_row(
        "SELECT count(*) FROM sync_conflict WHERE state='open'",
        [],
        |r| r.get(0),
    )?;
    let synced: Option<String> = db.query_row(
        "SELECT last_successful_fetch_at FROM local_sync_status WHERE ledger_id='main'",
        [],
        |r| r.get(0),
    )?;
    Ok(serde_json::to_vec_pretty(&json!({
        "version":if ledger["accounts"].as_array().unwrap().iter().any(|a|!a["loan"].is_null()){2}else{1},"unit":"CNY_minor","projection":"working","exported_at":Utc::now().to_rfc3339(),
        "conflict_count":conflicts,"pending_count":ledger["pending"],"last_successful_sync_at":synced,
        "ledger":ledger
    }))?)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoricalBalance {
    id: String,
    account_id: String,
    name: String,
    before: Option<i64>,
    after: i64,
    at: String,
    reason: String,
    kind: Option<String>,
    #[serde(default)]
    checked: bool,
    settlement: Option<Settlement>,
}

pub(crate) fn restore_history(
    db: &Connection,
    account: &Account,
    history: &[HistoricalBalance],
) -> Result<()> {
    let mut insert = db.prepare_cached(
        "INSERT INTO import_history(id,account_id,name,before_minor,after_minor,recorded_at,note,kind,checked,settlement)
         SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10 WHERE NOT EXISTS(SELECT 1 FROM balance_change WHERE id=?1)"
    )?;
    for row in history.iter().rev() {
        ensure!(
            valid_id(&row.id)
                && row.account_id == account.id
                && valid_name(&row.name)
                && valid_name(&row.reason)
                && valid_amount(row.after)
                && row.before.is_none_or(valid_amount)
                && DateTime::parse_from_rfc3339(&row.at).is_ok(),
            "历史记录的编号、账户、金额或日期无效"
        );
        let kind = row.kind.as_deref().unwrap_or_else(|| {
            if row.before.is_none() {
                "opening"
            } else if row.reason.contains("更正") {
                "correction"
            } else {
                "adjustment"
            }
        });
        ensure!(
            matches!(
                kind,
                "opening" | "adjustment" | "correction" | "check" | "resolution"
            ) && (kind == "opening") == row.before.is_none(),
            "历史记录类型无效"
        );
        if let Some(s) = &row.settlement {
            ensure!(
                valid_id(&s.id)
                    && valid_amount(s.principal)
                    && s.principal > 0
                    && valid_amount(s.interest)
                    && matches!(s.mode.as_str(), "withdraw" | "principal" | "compound"),
                "历史支取明细无效"
            );
        }
        let settlement = row
            .settlement
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        ensure!(
            insert.execute(params![
                row.id,
                row.account_id,
                row.name,
                row.before,
                row.after,
                row.at,
                row.reason,
                kind,
                row.checked,
                settlement
            ])? == 1,
            "重复的历史记录编号"
        );
    }
    Ok(())
}

pub(crate) fn settlement(value: Option<String>) -> rusqlite::Result<Value> {
    value
        .map(|s| {
            serde_json::from_str(&s).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    9,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })
        .unwrap_or(Ok(Value::Null))
}
