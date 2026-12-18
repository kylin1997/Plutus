use crate::{Account, Deposit, Expense, Holding};
use rusqlite::{Connection, Row};
use serde_json::{json, Value};

pub(crate) fn read_account(row: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        loan: None,
        id: row.get("id")?,
        revision: row.get("local_revision")?,
        category: row.get("category")?,
        subtype: row.get("subtype")?,
        name: row.get("name")?,
        institution: row
            .get::<_, Option<String>>("institution")?
            .unwrap_or_default(),
        note: row.get::<_, Option<String>>("note")?.unwrap_or_default(),
        balance: row.get("balance_minor")?,
        archived: row.get::<_, Option<String>>("archived_at")?.is_some(),
        checked_at: row.get("last_checked_at")?,
        mode: row.get("investment_mode")?,
        cash: row.get("cash_minor")?,
        deposits: Vec::new(),
        holdings: Vec::new(),
    })
}

pub(crate) fn read_details(db: &Connection, account: &mut Account) -> rusqlite::Result<()> {
    if account.subtype == "贷款" {
        account.loan = crate::loan::load(db, &account.id, account.balance)?;
    }
    if account.subtype == "储蓄卡" {
        account.deposits = db.prepare_cached(
            "SELECT * FROM term_deposit WHERE account_id=?1 AND closed_at IS NULL ORDER BY due_date,id"
        )?.query_map([&account.id],|row| Ok(Deposit {
            id:row.get("id")?,
            name:row.get("name")?,
            principal:row.get("principal_minor")?,
            start:row.get("start_date")?,
            due:row.get("due_date")?,
            rate:row.get::<_,Option<String>>("annual_rate")?.unwrap_or_default(),
            estimated:row.get("estimated_interest_minor")?,
            renew:row.get("auto_renew")?,
            remind:row.get("remind")?,
        }))?.collect::<rusqlite::Result<_>>()?;
    }
    if account.mode == "detail" {
        account.holdings = db
            .prepare_cached(
                "SELECT * FROM holding WHERE account_id=?1 AND archived_at IS NULL ORDER BY rowid",
            )?
            .query_map([&account.id], |row| {
                Ok(Holding {
                    id: row.get("id")?,
                    name: row.get("name")?,
                    code: row.get::<_, Option<String>>("code")?.unwrap_or_default(),
                    subtype: row.get("subtype")?,
                    quantity: row.get("quantity")?,
                    cost_price: row.get("cost_price")?,
                    current_price: row.get("current_price")?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(())
}

pub fn accounts(db: &Connection) -> rusqlite::Result<Vec<Account>> {
    let mut accounts = db
        .prepare("SELECT * FROM account ORDER BY rowid")?
        .query_map([], read_account)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for account in &mut accounts {
        read_details(db, account)?;
    }
    Ok(accounts)
}

pub(crate) fn snapshot(db: &Connection) -> rusqlite::Result<Value> {
    let accounts = accounts(db)?;
    let expenses = db
        .prepare(
            "SELECT i.*,p.year,coalesce(r.revision,0) AS revision FROM plan_item i
         JOIN annual_plan p ON p.id=i.plan_id LEFT JOIN expense_revision r ON r.id=i.id
         WHERE i.kind='stable' AND i.frequency IN ('monthly','annual') AND i.policy_id IS NULL
         ORDER BY p.year,i.start_month,i.rowid",
        )?
        .query_map([], |row| {
            Ok(Expense {
                id: row.get("id")?,
                revision: row.get("revision")?,
                name: row.get("name")?,
                amount: row.get("amount_minor")?,
                frequency: row.get("frequency")?,
                year: row.get("year")?,
                start: row.get("start_month")?,
                end: row.get("end_month")?,
                deleted: false,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let history = db.prepare(
        "SELECT b.id,b.account_id,coalesce(c.name,a.name),b.before_minor,b.after_minor,b.recorded_at,
          coalesce(b.note,b.kind), b.kind, b.checked, json_extract(c.details_json,'$.settlement'), b.rowid AS seq
         FROM balance_change b JOIN account a ON a.id=b.account_id
         LEFT JOIN account_change c ON c.account_id=b.account_id AND c.operation_id=b.operation_id
         WHERE b.state<>'superseded'
         UNION ALL
         SELECT id,account_id,name,before_minor,after_minor,recorded_at,note,kind,checked,settlement,rowid FROM import_history
         ORDER BY 6 DESC,seq DESC"
    )?.query_map([],|row| Ok(json!({
        "id":row.get::<_,String>(0)?,
        "account_id":row.get::<_,String>(1)?,
        "name":row.get::<_,String>(2)?,
        "before":row.get::<_,Option<i64>>(3)?,
        "after":row.get::<_,i64>(4)?,
        "at":row.get::<_,String>(5)?,
        "reason":row.get::<_,String>(6)?,
        "kind":row.get::<_,String>(7)?,
        "checked":row.get::<_,bool>(8)?,
        "settlement":crate::transfer::settlement(row.get(9)?)?,
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let pending:i64 = db.query_row(
        "SELECT count(*) FROM local_operation WHERE state IN ('pending','sending','failed','conflict')",
        [], |r| r.get(0)
    )?;
    let (schedules, loan_months) = crate::loan::projections(&accounts)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    let mut snapshot = json!({"loan_replacements":crate::loan::replacements(&accounts),"schedules":schedules,"loan_months":loan_months,"accounts":accounts,"expenses":expenses,"history":history,"pending":pending});
    let deleted = db
        .prepare(
            "SELECT id,revision FROM expense_revision WHERE NOT EXISTS
         (SELECT 1 FROM plan_item WHERE id=expense_revision.id)",
        )?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()?;
    if !deleted.is_empty() {
        snapshot["deleted_expenses"] = json!(deleted);
    }
    Ok(snapshot)
}
