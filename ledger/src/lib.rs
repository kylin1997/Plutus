//! SQLite is the source of truth for the UI and CLI. Each edit updates its
//! working rows, history and outbox in the same write transaction.
pub mod loan;
mod model;
mod read;
mod transfer;
pub use transfer::export;
pub mod storage;
pub mod sync;

pub use model::{valuation, Account, Deposit, Expense, Holding};
pub use read::accounts;

use anyhow::{ensure, Result};
use chrono::{SecondsFormat, Utc};
use model::{Change, Settlement};
use read::{read_account, read_details};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::path::Path;
use uuid::Uuid;

const SCHEMA: &str = include_str!("../../docs/Plutus-schema.sql");

pub fn open(path: &Path) -> Result<Connection, String> {
    open_impl(path, true).map_err(|e| e.to_string())
}

pub fn open_existing(path: &Path) -> Result<Connection, String> {
    open_impl(path, false).map_err(|e| e.to_string())
}

fn open_impl(path: &Path, create: bool) -> Result<Connection> {
    let mut db = if create {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Connection::open(path)?
    } else {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?
    };
    db.busy_timeout(std::time::Duration::from_secs(4))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let empty = tx.query_row(
        "SELECT count(*)=0 FROM sqlite_schema WHERE type='table'",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    if empty {
        tx.execute_batch(SCHEMA)?;
    }
    let version: String = tx.query_row(
        "SELECT value FROM schema_meta WHERE key='schema_version'",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        matches!(version.as_str(), "3-draft" | "4-loans"),
        "账本格式不兼容，无法打开版本 {version}"
    );
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS expense_revision(id TEXT PRIMARY KEY,revision INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS import_history(
           id TEXT PRIMARY KEY, account_id TEXT NOT NULL REFERENCES account(id), name TEXT NOT NULL,
           before_minor INTEGER, after_minor INTEGER NOT NULL, recorded_at TEXT NOT NULL, note TEXT NOT NULL,
           kind TEXT NOT NULL, checked INTEGER NOT NULL, settlement TEXT);
         CREATE TABLE IF NOT EXISTS save_receipt(id TEXT PRIMARY KEY,request TEXT NOT NULL);
         INSERT OR IGNORE INTO ledger(id,name,time_zone) VALUES ('main','家庭账本','Asia/Shanghai');
         INSERT OR IGNORE INTO local_sync_status(ledger_id) VALUES ('main');"
    )?;
    tx.execute_batch(loan::SCHEMA)?;
    tx.commit()?;

    Ok(db)
}

pub fn snapshot(db: &Connection) -> Result<Value, String> {
    let result = if db.is_autocommit() {
        db.unchecked_transaction().and_then(|tx| {
            let data = read::snapshot(&tx)?;
            tx.commit()?;
            Ok(data)
        })
    } else {
        read::snapshot(db)
    };
    result.map_err(|e| e.to_string())
}

pub fn save(db: &mut Connection, changes: Value, operation_id: &str) -> Result<(), String> {
    save_batch(db, changes, operation_id, false).map_err(|e| e.to_string())
}

pub fn validate_import(db: &mut Connection, changes: Value) -> Result<(), String> {
    save_batch(db, changes, &Uuid::new_v4().to_string(), true).map_err(|e| e.to_string())
}

fn save_batch(
    db: &mut Connection,
    changes: Value,
    operation_id: &str,
    preview: bool,
) -> Result<()> {
    ensure!(model::valid_id(operation_id), "操作编号无效");
    let request = serde_json::to_string(&changes)?;
    let edits: Vec<Change> = serde_json::from_value(changes)?;
    ensure!(!edits.is_empty(), "没有需要保存的项目");
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing: Option<String> = tx
        .query_row(
            "SELECT request FROM save_receipt WHERE id=?1",
            [operation_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(original) = existing {
        ensure!(original == request, "重复操作编号对应不同内容");
        return Ok(());
    }
    let paired = loan::validate_batch(&tx, &edits)?;
    if edits.iter().any(
        |edit| matches!(edit,Change::Account{account,history:Some(_),..} if account.loan.is_some()),
    ) {
        // The first sync after a restore must check the entire private zone
        // before it can upload the restored working state as new records.
        tx.execute(
            "INSERT OR REPLACE INTO schema_meta(key,value) VALUES('loan_restore_pending','1')",
            [],
        )?;
    }
    let at = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
    for (index, mut edit) in edits.into_iter().enumerate() {
        let op = if index == 0 {
            operation_id.to_owned()
        } else {
            format!("{operation_id}#{index}")
        };
        apply(&tx, &mut edit, &op, &at, false)?;
        let (kind, id) = match &edit {
            Change::Account { account, .. } => ("account", &account.id),
            Change::Expense { expense } => ("expense", &expense.id),
        };
        let key = format!("{kind}:{id}");
        let payload = serde_json::to_string(&edit)?;
        if paired {
            tx.execute(
                "INSERT INTO operation_member(group_id,operation_id,aggregate_key) VALUES(?,?,?)",
                params![operation_id, op, key],
            )?;
        }
        tx.execute(
            "INSERT INTO local_operation(operation_id,aggregate_key,base_cloud_version,payload_json,depends_on,state,recorded_at,sequence)
             VALUES (?1,?2,(SELECT server_version FROM confirmed_record WHERE entity_type=?3 AND entity_id=?4),?5,
                (SELECT operation_id FROM local_operation WHERE aggregate_key=?2 AND state IN ('pending','sending','failed','conflict') ORDER BY sequence DESC LIMIT 1),
                'pending',?6,(SELECT coalesce(max(sequence),0)+1 FROM local_operation))",
            params![op,key,kind,id,payload,at]
        )?;
    }
    tx.execute(
        "INSERT INTO save_receipt(id,request) VALUES (?1,?2)",
        params![operation_id, request],
    )?;
    if preview {
        tx.rollback()?;
    } else {
        tx.commit()?;
    }
    Ok(())
}

/// The sync service owns the transaction containing the received version,
/// confirmed record, cursor and working data.
pub fn apply_remote(
    db: &Connection,
    change: Value,
    operation_id: &str,
    at: &str,
) -> Result<(), String> {
    if db.is_autocommit() {
        return Err("同步需要在事务中执行".into());
    }
    let mut edit = serde_json::from_value(change).map_err(|e| e.to_string())?;
    apply(db, &mut edit, operation_id, at, true).map_err(|e| e.to_string())
}

fn apply(db: &Connection, edit: &mut Change, op: &str, at: &str, remote: bool) -> Result<()> {
    match edit {
        Change::Account {
            account,
            reason,
            checked,
            settlement,
            history,
        } => {
            account.name = account.name.trim().to_owned();
            account.institution = account.institution.trim().to_owned();
            account.validate()?;
            let mut old = db
                .query_row(
                    "SELECT * FROM account WHERE id=?1",
                    [&account.id],
                    read_account,
                )
                .optional()?;
            let revision = old.as_ref().map_or(0, |a| a.revision);
            if let Some(previous) = old.as_mut() {
                read_details(db, previous)?;
            }
            if !remote {
                ensure!(account.revision == revision, "账户已更新，请重新核对");
                account.checked_at = if history.is_some() {
                    ensure!(
                        old.is_none() && !*checked && settlement.is_none(),
                        "历史只能导入新账户"
                    );
                    ensure!(
                        account
                            .checked_at
                            .as_ref()
                            .is_none_or(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok()),
                        "核对日期无效"
                    );
                    account.checked_at.clone()
                } else if *checked {
                    Some(at.to_owned())
                } else {
                    old.as_ref().and_then(|a| a.checked_at.clone())
                };
                if let Some(s) = settlement.as_ref() {
                    let previous = old
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("存单所属账户不存在"))?;
                    s.validate(previous, account)?;
                }
            }
            account.revision = revision + 1;
            write_account(db, account, at, remote)?;
            write_details(db, account, settlement.as_ref(), at)?;
            loan::store(db, account)?;
            if let Some(rows) = history {
                ensure!(!remote, "同步记录不可带入本地备份");
                transfer::restore_history(db, account, rows)?;
            }
            let before = old.as_ref().map(|a| a.balance);
            let kind = match before {
                None => "opening",
                Some(_) if reason.contains("更正") => "correction",
                Some(balance) if *checked && balance == account.balance => "check",
                _ => "adjustment",
            };
            let state = if remote { "confirmed" } else { "pending" };
            let confirmed_at = remote.then_some(at);
            db.execute(
                "INSERT INTO balance_change(id,operation_id,account_id,kind,before_minor,after_minor,checked,recorded_at,confirmed_at,note,state)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![Uuid::new_v4().to_string(),op,account.id,kind,before,account.balance,*checked,at,confirmed_at,reason.as_str(),state]
            )?;
            let details =
                json!({"before":old,"after":account,"settlement":settlement,"reason":reason});
            db.execute(
                "INSERT INTO account_change(id,operation_id,account_id,name,category,subtype,currency,institution,archived_at,details_json,recorded_at,confirmed_at,state)
                 VALUES (?1,?2,?3,?4,?5,?6,'CNY',?7,?8,?9,?10,?11,?12)",
                params![Uuid::new_v4().to_string(),op,account.id,account.name,account.category,account.subtype,
                  account.institution,account.archived.then_some(at),details.to_string(),at,confirmed_at,state]
            )?;
        }
        Change::Expense { expense } => write_expense(db, expense, remote)?,
    }
    Ok(())
}

fn write_account(db: &Connection, a: &Account, at: &str, remote: bool) -> Result<()> {
    let status = if remote { "synced" } else { "pending" };
    db.execute(
        "INSERT INTO account(id,ledger_id,name,category,subtype,balance_minor,institution,investment_mode,cash_minor,
             note,archived_at,local_revision,created_at,last_recorded_at,last_checked_at,sync_state,last_confirmed_at)
         VALUES (?1,'main',?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12,?13,?14,?15)
         ON CONFLICT(id) DO UPDATE SET
           name=excluded.name,category=excluded.category,subtype=excluded.subtype,balance_minor=excluded.balance_minor,
           institution=excluded.institution,investment_mode=excluded.investment_mode,cash_minor=excluded.cash_minor,
           note=excluded.note,archived_at=excluded.archived_at,local_revision=excluded.local_revision,
           last_recorded_at=excluded.last_recorded_at,last_checked_at=excluded.last_checked_at,sync_state=excluded.sync_state,
           last_confirmed_at=coalesce(excluded.last_confirmed_at,account.last_confirmed_at)",
        params![a.id,a.name,a.category,a.subtype,a.balance,a.institution,a.mode,a.cash,a.note,
            a.archived.then_some(at),a.revision,at,a.checked_at,status,remote.then_some(at)]
    )?;
    Ok(())
}

fn write_details(
    db: &Connection,
    a: &Account,
    settlement: Option<&Settlement>,
    at: &str,
) -> Result<()> {
    if let Some(s) = settlement.filter(|s| !a.deposits.iter().any(|d| d.id == s.id)) {
        db.execute(
            "UPDATE term_deposit SET closed_at=?1,settlement=?2,interest_minor=?3 WHERE id=?4 AND account_id=?5 AND closed_at IS NULL",
            params![at,s.mode,s.interest,s.id,a.id]
        )?;
    }
    db.execute(
        "DELETE FROM term_deposit WHERE account_id=?1 AND closed_at IS NULL",
        [&a.id],
    )?;
    for d in &a.deposits {
        db.execute(
            "INSERT INTO term_deposit(id,account_id,name,principal_minor,start_date,due_date,annual_rate,estimated_interest_minor,auto_renew,remind)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![d.id,a.id,d.name,d.principal,d.start,d.due,d.rate,d.estimated,d.renew,d.remind]
        )?;
    }
    db.execute("DELETE FROM holding WHERE account_id=?1", [&a.id])?;
    for h in &a.holdings {
        db.execute(
            "INSERT INTO holding(id,account_id,name,code,subtype,quantity,cost_price,current_price)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                h.id,
                a.id,
                h.name,
                h.code,
                h.subtype,
                h.quantity,
                h.cost_price,
                h.current_price
            ],
        )?;
    }
    Ok(())
}

fn write_expense(db: &Connection, e: &mut Expense, remote: bool) -> Result<()> {
    e.name = e.name.trim().to_owned();
    e.validate()?;
    if !remote && (e.deleted || e.frequency != "monthly") && e.revision > 0 {
        ensure!(
            !loan::replacements(&accounts(db)?).contains_key(e.id.as_str()),
            "该手工月供已有贷款替换记录，请保留原项目以核对历史"
        );
    }
    let revision: i64 = db
        .query_row(
            "SELECT revision FROM expense_revision WHERE id=?1",
            [&e.id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    ensure!(remote || e.revision == revision, "开支已更新，请重新核对");
    e.revision = revision + 1;
    db.execute(
        "INSERT INTO expense_revision(id,revision) VALUES (?1,?2)
                ON CONFLICT(id) DO UPDATE SET revision=excluded.revision",
        params![e.id, e.revision],
    )?;
    if e.deleted {
        db.execute("DELETE FROM plan_item WHERE id=?1", [&e.id])?;
    } else {
        let plan:String=db.query_row(
            "INSERT INTO annual_plan(id,ledger_id,year,local_revision) VALUES (?1,'main',?2,1)
             ON CONFLICT(ledger_id,year) DO UPDATE SET local_revision=local_revision+1 RETURNING id",
            params![format!("plan-{}",e.year),e.year],|r|r.get(0)
        )?;
        db.execute("INSERT INTO plan_item(id,plan_id,name,kind,amount_minor,frequency,start_month,end_month)
            VALUES (?1,?2,?3,'stable',?4,?5,?6,?7)
            ON CONFLICT(id) DO UPDATE SET plan_id=excluded.plan_id,name=excluded.name,amount_minor=excluded.amount_minor,
            frequency=excluded.frequency,start_month=excluded.start_month,end_month=excluded.end_month",
            params![e.id,plan,e.name,e.amount,e.frequency,e.start,e.end])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
