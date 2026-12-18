use super::{schedule, Loan, Schedule, Strategy};
use crate::{
    model::{valid_amount, valid_id, Change},
    Account,
};
use anyhow::{ensure, Result};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub(crate) const SCHEMA: &str = include_str!("../../../docs/Plutus-loans.sql");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub kind: String,
    pub terms: Loan,
    pub linked: bool,
    pub card: Option<String>,
    pub pending: bool,
    pub events: Vec<LoanEvent>,
    pub replacement: Option<String>,
    pub linked_from: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LoanEvent {
    pub id: String,
    pub kind: String,
    pub date: String,
    pub before: Option<Loan>,
    pub after: Loan,
    pub principal: i64,
    pub interest: i64,
    pub fee: i64,
    pub debit: i64,
    pub strategy: Option<Strategy>,
    pub card: Option<String>,
    pub card_balance: Option<i64>,
    pub corrects: Option<String>,
    pub regular: bool,
    #[serde(default)]
    pub linked: Option<bool>,
    #[serde(default)]
    pub linked_from: Option<String>,
    #[serde(default)]
    pub replacement: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Monthly {
    pub account_id: String,
    pub name: String,
    pub year: i64,
    pub month: i64,
    pub amount: i64,
    pub replacement: Option<String>,
}

impl Profile {
    pub(crate) fn validate(&self, a: &Account) -> Result<()> {
        ensure!(
            a.subtype == "贷款"
                && matches!(self.kind.as_str(), "房贷" | "车贷" | "消费贷" | "其他贷款"),
            "贷款类别无效"
        );
        ensure!(
            self.terms.principal == a.balance && a.archived == (a.balance == 0),
            "贷款本金或结清状态不一致"
        );
        NaiveDate::parse_from_str(&format!("{}-01", self.linked_from), "%Y-%m-%d")?;
        ensure!(self.linked_from.len() == 7, "月供起始月份无效");
        let mut seen = HashSet::new();
        let mut previous: Option<&LoanEvent> = None;
        let mut paid = HashSet::new();
        let mut latest: Option<&LoanEvent> = None;
        for e in self.events.iter().rev() {
            ensure!(
                valid_id(&e.id) && seen.insert(&e.id),
                "贷款记录编号无效或重复"
            );
            NaiveDate::parse_from_str(&e.date, "%Y-%m-%d")?;
            ensure!(
                e.before.as_ref() == previous.map(|p| &p.after)
                    && (previous.is_none() == (e.kind == "open")),
                "贷款记录不连续"
            );
            ensure!(
                matches!(
                    e.kind.as_str(),
                    "open" | "edit" | "rate" | "payment" | "prepay" | "close" | "restore" | "card"
                ),
                "未知贷款操作"
            );
            ensure!(
                [e.principal, e.interest, e.fee, e.debit]
                    .into_iter()
                    .all(valid_amount)
                    && e.card_balance.is_none_or(valid_amount),
                "还款金额无效"
            );
            ensure!(e.card_balance.is_none() || e.card.is_some(), "缺少还款卡");
            if let Some(month) = &e.linked_from {
                ensure!(month.len() == 7, "关联月份无效");
                NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")?;
            }
            ensure!(
                e.regular == (e.kind == "payment")
                    && (e.kind != "card" || e.before.as_ref() == Some(&e.after)),
                "还款类型与条款不符"
            );
            if e.after.principal == 0 {
                ensure!(e.after.periods == 0, "结清后不能有剩余期数")
            } else {
                schedule(&e.after)?;
            }
            if matches!(e.kind.as_str(), "payment" | "prepay" | "close") {
                ensure!(
                    e.debit == e.principal + e.interest + e.fee,
                    "还款明细与扣款金额不一致"
                );
            }
            if let Some(target) = &e.corrects {
                let original = latest
                    .filter(|v| &v.id == target)
                    .ok_or_else(|| anyhow::anyhow!("纠正必须引用最近的还款记录"))?;
                if e.kind == "restore" {
                    ensure!(
                        original.after.principal == 0 && original.before.as_ref() == Some(&e.after),
                        "纠正必须对应原结清记录"
                    );
                    if original.regular {
                        let due = e.after.next_due;
                        paid.remove(&(due.year(), due.month()));
                    }
                } else {
                    ensure!(
                        matches!(e.kind.as_str(), "payment" | "prepay")
                            && original.kind == e.kind
                            && e.regular == original.regular,
                        "纠正类型不匹配"
                    );
                }
            } else {
                ensure!(e.kind != "restore", "缺少结清引用");
                if e.regular {
                    let due = e
                        .before
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("缺少还款前条款"))?
                        .next_due;
                    ensure!(paid.insert((due.year(), due.month())), "本期已核对");
                    ensure!(
                        e.after.principal == 0 || e.after.next_due > due,
                        "下一期还款日必须推进"
                    );
                }
            }
            if e.kind != "card" {
                latest = Some(e);
            }
            previous = Some(e);
        }
        ensure!(
            previous.map(|e| &e.after) == Some(&self.terms),
            "当前条款与历史不一致"
        );
        Ok(())
    }
}

pub(crate) fn validate_batch(db: &Connection, edits: &[Change]) -> Result<bool> {
    let mut paired = false;
    for change in edits {
        let Change::Account {
            account: a,
            history,
            ..
        } = change
        else {
            continue;
        };
        let old = load(db, &a.id, a.balance)?;
        let Some(p) = &a.loan else {
            ensure!(old.is_none(), "请在贷款管理中更新");
            continue;
        };
        let restore = history.is_some();
        if restore {
            ensure!(db.query_row("SELECT NOT EXISTS(SELECT 1 FROM account) AND NOT EXISTS(SELECT 1 FROM expense_revision)",[],|r|r.get::<_,bool>(0))?,"贷款备份只能恢复到空账本");
        } else {
            let tail = old
                .as_ref()
                .map(|v| v.events.as_slice())
                .unwrap_or_default();
            ensure!(p.events.get(1..) == Some(tail), "贷款已更新，请重新核对");
            let e = &p.events[0];
            if let Some(amount) = e.card_balance {
                let card = edits
                    .iter()
                    .find_map(|m| match m {
                        Change::Account {
                            account: c,
                            checked: true,
                            ..
                        } if Some(&c.id) == e.card.as_ref() => Some(c),
                        _ => None,
                    })
                    .ok_or_else(|| anyhow::anyhow!("还款卡必须在同一笔操作中核对"))?;
                card.validate()?;
                ensure!(
                    edits.len() == 2
                        && card.subtype == "储蓄卡"
                        && !card.archived
                        && card.demand() == amount,
                    "还款卡核对金额不一致"
                );
                let mut original = db.query_row(
                    "SELECT * FROM account WHERE id=?",
                    [&card.id],
                    crate::read_account,
                )?;
                crate::read_details(db, &mut original)?;
                ensure!(
                    serde_json::to_value(&card.deposits)?
                        == serde_json::to_value(&original.deposits)?,
                    "核对还款不能修改定期存单"
                );
                paired = true;
            }
        }
        for id in p
            .card
            .iter()
            .chain(p.events.iter().filter_map(|e| e.card.as_ref()))
        {
            let present = edits.iter().any(
                |m| matches!(m,Change::Account{account:c,..} if &c.id==id&&c.subtype=="储蓄卡"),
            );
            ensure!(
                present
                    || db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM account WHERE id=?1 AND subtype='储蓄卡')",
                        [id],
                        |r| r.get::<_, bool>(0)
                    )?,
                "关联储蓄卡不存在"
            );
        }
        for id in p
            .replacement
            .iter()
            .chain(p.events.iter().filter_map(|e| e.replacement.as_ref()))
            .collect::<HashSet<_>>()
        {
            ensure!(edits.iter().any(|m|matches!(m,Change::Expense{expense:x} if &x.id==id&&!x.deleted&&x.frequency=="monthly"))||db.query_row("SELECT EXISTS(SELECT 1 FROM plan_item WHERE id=?1 AND frequency='monthly')",[id],|r|r.get::<_,bool>(0))?,"被替换的月度开支不存在");
        }
    }
    Ok(paired)
}

pub(crate) fn store(db: &Connection, a: &Account) -> Result<()> {
    let Some(p) = &a.loan else { return Ok(()) };
    db.execute(
        "UPDATE schema_meta SET value='4-loans' WHERE key='schema_version'",
        [],
    )?;
    db.execute("INSERT INTO loan(account_id,kind,linked,card,pending,replacement,linked_from) VALUES(?,?,?,?,?,?,?) ON CONFLICT(account_id) DO UPDATE SET kind=excluded.kind,linked=excluded.linked,card=excluded.card,pending=excluded.pending,replacement=excluded.replacement,linked_from=excluded.linked_from",params![a.id,p.kind,p.linked,p.card,p.pending,p.replacement,p.linked_from])?;
    db.execute("DELETE FROM loan_repayment WHERE account_id=?", [&a.id])?;
    let mut stmt = db.prepare_cached(
        "INSERT INTO loan_repayment(id,account_id,seq,event_json) VALUES(?,?,?,?)",
    )?;
    for (seq, e) in p.events.iter().rev().enumerate() {
        stmt.execute(params![e.id, a.id, seq, serde_json::to_string(e)?])?;
    }
    Ok(())
}
pub(crate) fn load(db: &Connection, id: &str, balance: i64) -> rusqlite::Result<Option<Profile>> {
    if !db.table_exists(None, "loan")? {
        return Ok(None);
    }
    db.query_row(
        "SELECT kind,linked,card,pending,replacement,linked_from FROM loan WHERE account_id=?",
        [id],
        |r| {
            let mut stmt = db.prepare_cached(
                "SELECT event_json FROM loan_repayment WHERE account_id=? ORDER BY seq DESC",
            )?;
            let events = stmt
                .query_map([id], |row| {
                    serde_json::from_str::<LoanEvent>(&row.get::<_, String>(0)?).map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut terms = events
                .first()
                .ok_or(rusqlite::Error::InvalidQuery)?
                .after
                .clone();
            terms.principal = balance;
            Ok(Profile {
                kind: r.get(0)?,
                linked: r.get(1)?,
                card: r.get(2)?,
                pending: r.get(3)?,
                replacement: r.get(4)?,
                linked_from: r.get(5)?,
                events,
                terms,
            })
        },
    )
    .optional()
}

/// Replacing a manual plan retires that item from its effective month.
/// Closing, unlinking or changing a loan must not resurrect earlier items.
pub fn replacements(accounts: &[Account]) -> std::collections::BTreeMap<&str, &str> {
    let mut result = std::collections::BTreeMap::new();
    for p in accounts.iter().filter_map(|a| a.loan.as_ref()) {
        let versions = p
            .events
            .iter()
            .filter_map(|e| Some((e.replacement.as_deref()?, e.linked_from.as_deref()?)));
        for (id, month) in versions.chain(
            p.replacement
                .as_deref()
                .map(|id| (id, p.linked_from.as_str())),
        ) {
            let cutoff = result.entry(id).or_insert(month);
            *cutoff = month.min(*cutoff);
        }
    }
    result
}

pub(crate) fn projections(
    accounts: &[Account],
) -> Result<(HashMap<String, Schedule>, Vec<Monthly>)> {
    let mut plans = HashMap::new();
    let mut months = Vec::new();
    for a in accounts {
        let Some(p) = &a.loan else { continue };
        let mut add = |due: NaiveDate, amount: i64, replacement: Option<String>| {
            months.push(Monthly {
                account_id: a.id.clone(),
                name: a.name.clone(),
                year: due.year().into(),
                month: due.month().into(),
                amount,
                replacement,
            })
        };
        let corrected: HashSet<_> = p
            .events
            .iter()
            .filter_map(|e| e.corrects.as_ref())
            .collect();
        // A correction replaces the amount of its original installment, even
        // though its own before snapshot already points to the next month.
        let mut due_by_event = HashMap::new();
        for e in p.events.iter().rev() {
            if let Some(before) = &e.before {
                let due = e
                    .corrects
                    .as_ref()
                    .and_then(|id| due_by_event.get(id))
                    .copied()
                    .unwrap_or(before.next_due);
                due_by_event.insert(&e.id, due);
            }
            if e.regular && !corrected.contains(&e.id) {
                if let Some(&due) = due_by_event.get(&e.id) {
                    if e.linked.unwrap_or(true)
                        && due.format("%Y-%m").to_string().as_str()
                            >= e.linked_from.as_deref().unwrap_or(&p.linked_from)
                    {
                        add(due, e.debit, e.replacement.clone());
                    }
                }
            }
        }
        if !a.archived {
            let plan = schedule(&p.terms)?;
            if p.linked {
                for row in &plan.rows {
                    if row.due.format("%Y-%m").to_string() >= p.linked_from {
                        add(row.due, row.payment, p.replacement.clone());
                    }
                }
            }
            plans.insert(a.id.clone(), plan);
        }
    }
    months.sort_by_key(|m| (m.year, m.month));
    Ok((plans, months))
}
pub fn monthly(accounts: &[Account], year: i64) -> Result<Vec<Monthly>> {
    Ok(projections(accounts)?
        .1
        .into_iter()
        .filter(|m| m.year == year)
        .collect())
}
