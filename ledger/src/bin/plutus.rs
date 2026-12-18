//! Read-only queries over one consistent local ledger snapshot.
use chrono::{NaiveDate, Utc};
use plutus_ledger::{
    loan::{self, Installment, Loan, Scenario, Schedule, Strategy},
    storage::{Location, DATABASE},
    valuation, Account, Holding,
};
use rusqlite::{types::ValueRef, Connection, OpenFlags, Params};
use serde_json::{json, Value};
use std::{collections::BTreeMap, env, path::PathBuf, process::ExitCode, time::Duration};

const USAGE: &str =
    "plutus <status|sync-status|accounts|summary|history|investments|cashflow|expenses|policies|loans>
  [--database PATH] [--json] [--projection working|confirmed]
  accounts: [--include-archived]
  history: [--account ID] [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--include-superseded]
  cashflow, expenses: --year YYYY
  loans list: [--include-archived]
  loans show ID
  loans schedule|history ID: [--from YYYY-MM-DD] [--to YYYY-MM-DD]
  loans simulate ID: --amount CNY [--amount CNY ...] --strategy shorten|reduce|settle
    [--fee CNY] [--after-period N]
  Confirmed projection is available for status, accounts, summary, history and loans.";

#[derive(Default)]
struct Options {
    command: String,
    database: Option<PathBuf>,
    confirmed: bool,
    archived: bool,
    superseded: bool,
    account: Option<String>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    year: Option<i32>,
    loan_cmd: Option<String>,
    amounts: Vec<i64>,
    fee: i64,
    after_period: u32,
    strategy: Option<Strategy>,
}

fn parse() -> Result<Options, &'static str> {
    let mut args = env::args_os().skip(1);
    let mut options = Options::default();
    let mut database = None;
    options.command = args
        .next()
        .and_then(|v| v.into_string().ok())
        .ok_or(USAGE)?;
    let command = options.command.as_str();
    if command == "loans" {
        let subcommand = args
            .next()
            .and_then(|v| v.into_string().ok())
            .ok_or(USAGE)?;
        match subcommand.as_str() {
            "list" => {}
            "show" | "schedule" | "history" | "simulate" => {
                options.account = Some(
                    args.next()
                        .and_then(|v| v.into_string().ok())
                        .filter(|v| !v.is_empty() && !v.starts_with("--"))
                        .ok_or(USAGE)?,
                );
            }
            _ => return Err(USAGE),
        }
        options.loan_cmd = Some(subcommand);
    }
    let loan_cmd = options.loan_cmd.as_deref();
    let cashflow = matches!(command, "cashflow" | "expenses");
    if !(cashflow
        || matches!(
            command,
            "status"
                | "sync-status"
                | "accounts"
                | "summary"
                | "history"
                | "investments"
                | "policies"
                | "loans"
        ))
    {
        return Err(USAGE);
    }
    while let Some(key) = args.next() {
        let flag = key.to_str().ok_or(USAGE)?;
        if flag == "--database" {
            database = Some(PathBuf::from(args.next().ok_or(USAGE)?));
            continue;
        }
        let mut value = || {
            args.next()
                .and_then(|v| v.into_string().ok())
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or(USAGE)
        };
        match flag {
            "--json" => {}
            "--projection" => {
                options.confirmed = match value()?.as_str() {
                    "working" => false,
                    "confirmed" => true,
                    _ => return Err(USAGE),
                }
            }
            "--include-archived" if command == "accounts" || loan_cmd == Some("list") => {
                options.archived = true
            }
            "--include-superseded" if command == "history" => options.superseded = true,
            "--account" if command == "history" => options.account = Some(value()?),
            "--from" | "--to"
                if command == "history" || matches!(loan_cmd, Some("schedule" | "history")) =>
            {
                let raw = value()?;
                let date = NaiveDate::parse_from_str(&raw, "%Y-%m-%d").map_err(|_| USAGE)?;
                if raw.len() != 10 || date.to_string() != raw || raw.starts_with("0000") {
                    return Err(USAGE);
                }
                if flag == "--from" {
                    options.from = Some(date);
                } else {
                    options.to = Some(date);
                }
            }
            "--amount" if loan_cmd == Some("simulate") => options
                .amounts
                .push(money(&value()?).filter(|n| *n > 0).ok_or(USAGE)?),
            "--fee" if loan_cmd == Some("simulate") => {
                options.fee = money(&value()?).ok_or(USAGE)?
            }
            "--after-period" if loan_cmd == Some("simulate") => {
                options.after_period = value()?.parse().map_err(|_| USAGE)?
            }
            "--strategy" if loan_cmd == Some("simulate") => {
                options.strategy = Some(match value()?.as_str() {
                    "shorten" => Strategy::Shorten,
                    "reduce" => Strategy::Reduce,
                    "settle" => Strategy::Settle,
                    _ => return Err(USAGE),
                });
            }
            "--year" if cashflow => {
                options.year = Some(
                    value()?
                        .parse()
                        .ok()
                        .filter(|y| (1900..=9999).contains(y))
                        .ok_or(USAGE)?,
                );
            }
            _ => return Err(USAGE),
        }
    }
    if loan_cmd == Some("simulate") && (options.strategy.is_none() || options.amounts.is_empty())
        || cashflow && options.year.is_none()
        || matches!((options.from,options.to),(Some(start),Some(end)) if start>end)
        || options.confirmed && (cashflow || matches!(command, "investments" | "policies"))
    {
        return Err(USAGE);
    }
    options.database = database;
    Ok(options)
}

fn money(raw: &str) -> Option<i64> {
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let cents = match fraction.as_bytes() {
        [] if !raw.contains('.') => 0,
        [a] if a.is_ascii_digit() => i64::from(a - b'0') * 10,
        [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => {
            i64::from(a - b'0') * 10 + i64::from(b - b'0')
        }
        _ => return None,
    };
    whole
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)
}

#[derive(Debug)]
struct InvalidLoan(String);

impl std::fmt::Display for InvalidLoan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for InvalidLoan {}

type QueryResult<T> = Result<T, Box<dyn std::error::Error>>;

fn rows(db: &Connection, sql: &str, params: impl Params) -> QueryResult<Vec<Value>> {
    let mut statement = db.prepare(sql)?;
    let mut cursor = statement.query(params)?;
    let mut output = Vec::new();
    while let Some(row) = cursor.next()? {
        let mut object = serde_json::Map::new();
        for (index, name) in row.as_ref().column_names().iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) if name.ends_with("_minor") => json!(n.to_string()),
                ValueRef::Integer(n) => json!(n),
                ValueRef::Text(s) => json!(std::str::from_utf8(s)?),
                _ => return Err("Unsupported column type".into()),
            };
            object.insert((*name).to_owned(), value);
        }
        output.push(Value::Object(object));
    }
    Ok(output)
}

fn status(db: &Connection) -> QueryResult<Value> {
    let sql = "SELECT
        (SELECT last_successful_fetch_at FROM local_sync_status LIMIT 1) last_successful_fetch_at,
        (SELECT last_successful_push_at FROM local_sync_status LIMIT 1) last_successful_push_at,
        (SELECT count(*) FROM sync_conflict WHERE state='open') conflict_count,
        count(*) FILTER (WHERE state IN ('pending','sending','failed')) pending_count,
        count(*) FILTER (WHERE state='failed') failed_count FROM local_operation";
    let mut metadata = rows(db, sql, [])?.pop().ok_or("Missing status")?;
    metadata["last_successful_sync_at"] = metadata["last_successful_fetch_at"].clone();
    Ok(metadata)
}

fn history(db: &Connection, options: &Options) -> QueryResult<Value> {
    let zone: String = db.query_row("SELECT time_zone FROM ledger", [], |row| row.get(0))?;
    let offset = match zone.as_str() {
        "Asia/Shanghai" => "+8 hours",
        "UTC" | "Etc/UTC" => "+0 hours",
        _ => return Err("Unsupported ledger timezone".into()),
    };
    let time = if options.confirmed {
        "confirmed_at"
    } else {
        "recorded_at"
    };
    let start = options.from.map(|d| d.to_string());
    let end = options.to.map(|d| d.to_string());
    let has_archive = !options.confirmed && db.table_exists(None, "import_history")?;
    let events = |table: &str| {
        let archive = if !has_archive {
            ""
        } else if table == "balance_change" {
            "UNION ALL SELECT id,NULL,account_id,kind,before_minor,after_minor,checked,
             recorded_at,NULL,note,'imported',rowid FROM import_history"
        } else {
            "UNION ALL SELECT h.id,NULL,h.account_id,h.name,a.category,a.subtype,a.currency,NULL,
             NULL,json_object('settlement',json(h.settlement),'reason',h.note),h.recorded_at,
             NULL,'imported',h.rowid FROM import_history h JOIN account a ON h.account_id=a.id"
        };
        let sql = format!(
            "SELECT * FROM (SELECT *,rowid AS sort_id FROM {table} {archive})
            WHERE (?1 IS NULL OR account_id=?1)
            AND (?2 IS NULL OR date({time},?4)>=?2)
            AND (?3 IS NULL OR date({time},?4)<=?3)
            AND (NOT ?5 OR state='confirmed')
            AND (?6 OR state<>'superseded')
            ORDER BY {time} DESC, sort_id DESC"
        );
        let mut results = rows(
            db,
            &sql,
            rusqlite::params![
                options.account,
                start,
                end,
                offset,
                options.confirmed,
                options.superseded
            ],
        )?;
        for event in &mut results {
            if let Some(fields) = event.as_object_mut() {
                fields.remove("sort_id");
            }
        }
        Ok::<_, Box<dyn std::error::Error>>(results)
    };
    Ok(
        json!({"balance_events":events("balance_change")?, "account_events":events("account_change")?}),
    )
}

fn cashflow(db: &Connection, year: i32) -> QueryResult<Value> {
    let items = rows(db, "SELECT i.*, CASE frequency WHEN 'monthly' THEN end_month-start_month+1 ELSE 1 END AS occurrences,
        amount_minor*(CASE frequency WHEN 'monthly' THEN end_month-start_month+1 ELSE 1 END) AS annual_amount_minor
        FROM plan_item i JOIN annual_plan p ON p.id=i.plan_id WHERE p.year=?1 ORDER BY i.sort_order,i.id",[year])?;
    let mut income = 0i128;
    let mut expense = 0i128;
    for item in &items {
        let amount = item["annual_amount_minor"]
            .as_str()
            .ok_or("Invalid plan")?
            .parse::<i128>()?;
        if item["kind"] == "income" {
            income += amount
        } else {
            expense += amount
        }
    }
    Ok(
        json!({"year":year, "items":items, "estimated_income_minor":income.to_string(),
        "estimated_expense_minor":expense.to_string(), "estimated_surplus_minor":(income-expense).to_string(),
        "basis":"plan_not_actual_transactions"}),
    )
}

fn ratio(numerator: i128, denominator: i128) -> Option<f64> {
    (denominator != 0).then(|| (numerator as f64 / denominator as f64 * 1e8).round() / 1e8)
}

fn summary(accounts: &[Account]) -> QueryResult<Value> {
    let mut categories = [
        ("liquid", 0i128),
        ("investment", 0),
        ("fixed_asset", 0),
        ("receivable", 0),
        ("liability", 0),
    ];
    let mut institutions = BTreeMap::<&str, (i128, i128)>::new();
    let (mut assets, mut debt) = (0i128, 0i128);
    for account in accounts {
        let amount = i128::from(account.balance);
        let (_, total) = categories
            .iter_mut()
            .find(|(cat, _)| *cat == account.category)
            .ok_or("Invalid category")?;
        *total += amount;
        let group = institutions.entry(account.institution.trim()).or_default();
        if account.category == "liability" {
            debt += amount;
            group.1 += amount;
        } else {
            assets += amount;
            group.0 += amount;
        }
    }
    let categories: Vec<_> = categories
        .into_iter()
        .map(|(category, amount)| {
            json!({
                "category":category,"amount_minor":amount.to_string(),
                "asset_share":if category=="liability" {None} else {ratio(amount,assets)}
            })
        })
        .collect();
    let institutions: Vec<_> = institutions
        .into_iter()
        .map(|(name, (assets, debt))| {
            json!({
                "institution":(!name.is_empty()).then_some(name), "assets_minor":assets.to_string(),
                "debt_minor":debt.to_string(), "net_minor":(assets-debt).to_string()
            })
        })
        .collect();
    Ok(
        json!({"currency":"CNY", "total_assets_minor":assets.to_string(), "total_liabilities_minor":debt.to_string(),
        "net_worth_minor":(assets-debt).to_string(), "liability_ratio":ratio(debt,assets),
        "categories":categories,"institutions":institutions}),
    )
}

fn holdings(holding: &Holding) -> QueryResult<Value> {
    let value = valuation(&holding.quantity, &holding.current_price)?;
    let cost = holding
        .cost_price
        .as_deref()
        .map(|price| valuation(&holding.quantity, price))
        .transpose()?;
    let unit = match holding.subtype.as_str() {
        "股票" => "股",
        "贵金属" => "克",
        _ => "份",
    };
    Ok(json!({
        "id":holding.id, "name":holding.name, "subtype":holding.subtype, "code":holding.code,
        "quantity":holding.quantity,"unit":unit,"cost_price":holding.cost_price,"current_price":holding.current_price,
        "market_value_minor":value.to_string(),"cost_minor":cost.map(|n| n.to_string()),
        "profit_minor":cost.map(|n|(value-n).to_string()),
        "profit_ratio":cost.and_then(|n|ratio((value-n).into(),n.into()))
    }))
}

fn account_details(account: &Account, metadata: &Value) -> QueryResult<Value> {
    let mut result = metadata.clone();
    let holdings: Vec<_> = account
        .holdings
        .iter()
        .map(holdings)
        .collect::<QueryResult<_>>()?;
    let deposits: Vec<_> = account
        .deposits
        .iter()
        .map(|d| {
            json!({
                "id":d.id,"name":d.name,"principal_minor":d.principal.to_string(),
                "start_date":d.start,"due_date":d.due,"annual_rate":d.rate,"auto_renew":d.renew,
                "remind":d.remind,"estimated_interest_minor":d.estimated.map(|n| n.to_string())
            })
        })
        .collect();
    let demand = (account.subtype == "储蓄卡").then(|| {
        let term: i128 = account
            .deposits
            .iter()
            .map(|d| i128::from(d.principal))
            .sum();
        (i128::from(account.balance) - term).to_string()
    });
    let fields = json!({
        "id":account.id,"name":account.name,"institution":account.institution,"note":account.note,
        "category":account.category,"subtype":account.subtype,"currency":"CNY","balance_minor":account.balance.to_string(),
        "archived":account.archived,"last_checked_at":account.checked_at,"local_revision":account.revision,
        "investment_mode":account.mode,"cash_minor":account.cash.map(|n| n.to_string()),"holdings":holdings,
        "term_deposits":deposits,"demand_minor":demand
    });
    result
        .as_object_mut()
        .ok_or("Invalid account metadata")?
        .extend(fields.as_object().unwrap().clone());
    Ok(result)
}

fn investments(db: &Connection, accounts: Vec<Value>) -> QueryResult<Value> {
    let mut result = Vec::new();
    let mut coverage = 0;
    let mut profit = 0i128;
    let mut holding_coverage = 0;
    let mut holding_profit = 0i128;
    let mut holding_cost = 0i128;
    for account in accounts
        .into_iter()
        .filter(|a| a["category"] == "investment")
    {
        let snapshot = rows(
            db,
            "SELECT * FROM investment_snapshot WHERE account_id=?1 AND state<>'superseded'
            ORDER BY recorded_at DESC,rowid DESC LIMIT 1",
            [account["id"].as_str().ok_or("Missing ID")?],
        )?
        .pop();
        if let Some(amount) = snapshot.as_ref().and_then(|s| s["profit_minor"].as_str()) {
            coverage += 1;
            profit += amount.parse::<i128>()?;
        }
        for holding in account["holdings"].as_array().ok_or("Invalid holdings")? {
            if let Some(amount) = holding["profit_minor"].as_str() {
                holding_coverage += 1;
                holding_profit += amount.parse::<i128>()?;
                holding_cost += holding["cost_minor"]
                    .as_str()
                    .ok_or("Invalid cost")?
                    .parse::<i128>()?;
            }
        }
        result.push(json!({"account":account,"latest_snapshot":snapshot}));
    }
    Ok(json!({
        "investments":result,
        "cumulative_profit_minor":(coverage>0).then(||profit.to_string()),
        "profit_coverage_count":coverage,"profit_basis":"each_account_since_its_own_tracking_start",
        "portfolio_annualized_rate":null,"holding_coverage_count":holding_coverage,
        "holding_profit_minor":(holding_coverage>0).then(||holding_profit.to_string()),
        "holding_profit_ratio":ratio(holding_profit,holding_cost)
    }))
}

fn projected_accounts(
    db: &Connection,
    confirmed: bool,
    metadata: &mut BTreeMap<String, Value>,
) -> QueryResult<Vec<Account>> {
    if confirmed {
        let mut accounts = Vec::new();
        for mut record in rows(db,"SELECT entity_id AS id, server_version, confirmed_at AS last_confirmed_at,
            payload_json, 'synced' AS sync_state FROM confirmed_record WHERE entity_type='account' ORDER BY entity_id",[])? {
            let payload:Value = serde_json::from_str(record["payload_json"].as_str().ok_or("Missing payload")?)?;
            let account:Account=serde_json::from_value(payload["account"].clone())?;
            if record["id"]!=account.id {return Err("Confirmed account ID mismatch".into());}
            record.as_object_mut().unwrap().remove("payload_json");
            metadata.insert(account.id.clone(),record);
            accounts.push(account);
        }
        Ok(accounts)
    } else {
        Ok(plutus_ledger::accounts(db)?)
    }
}

fn account_query(db: &Connection, options: &Options) -> QueryResult<Value> {
    let mut metadata = BTreeMap::new();
    let mut accounts = projected_accounts(db, options.confirmed, &mut metadata)?;
    if !options.confirmed && options.command != "summary" {
        for record in rows(
            db,
            "SELECT id, ledger_id, created_at, archived_at,
                last_recorded_at, last_confirmed_at, sync_state FROM account",
            [],
        )? {
            metadata.insert(
                record["id"].as_str().ok_or("Missing ID")?.to_owned(),
                record,
            );
        }
    }
    accounts.retain(|a| !a.archived || options.archived);
    if options.command == "summary" {
        return summary(&accounts);
    }
    let entries: Vec<_> = accounts
        .iter()
        .map(|a| account_details(a, metadata.get(&a.id).ok_or("Missing account metadata")?))
        .collect::<QueryResult<_>>()?;
    if options.command == "investments" {
        return investments(db, entries);
    }
    Ok(json!({"accounts":entries}))
}

fn loan_terms(terms: &Loan) -> Value {
    json!({
        "principal_minor":terms.principal.to_string(), "periods":terms.periods,
        "annual_rate_ppm":terms.annual_rate_ppm, "method":terms.method, "next_due":terms.next_due,
        "contract_day":terms.contract_day,
        "regular_amount_minor":terms.regular_amount.map(|n| n.to_string()),
        "changes":terms.changes
    })
}

fn installment(row: &Installment) -> Value {
    json!({
        "number":row.number, "due":row.due, "annual_rate_ppm":row.annual_rate_ppm,
        "opening_minor":row.opening.to_string(), "principal_minor":row.principal.to_string(),
        "interest_minor":row.interest.to_string(), "payment_minor":row.payment.to_string(),
        "closing_minor":row.closing.to_string()
    })
}

fn loan_summary(account: &Account) -> Value {
    json!({
        "id":account.id, "name":account.name, "institution":account.institution,
        "kind":account.loan.as_ref().map(|p| &p.kind),
        "principal_minor":account.balance.to_string(), "archived":account.archived,
        "status":if account.archived && account.balance == 0 && account.loan.is_some() {
            "settled"
        } else if account.archived {
            "archived"
        } else if account.loan.is_none() {
            "balance_only"
        } else {
            "active"
        },
        "pending":account.loan.as_ref().is_some_and(|p| p.pending),
        "last_checked_at":account.checked_at
    })
}

fn within(date: NaiveDate, options: &Options) -> bool {
    options.from.is_none_or(|from| date >= from) && options.to.is_none_or(|to| date <= to)
}

fn schedule_summary(schedule: &Schedule) -> Value {
    let principal: i128 = schedule
        .rows
        .iter()
        .map(|row| i128::from(row.principal))
        .sum();
    json!({
        "periods":schedule.rows.len(),
        "payoff_date":schedule.rows.last().map(|row|row.due),
        "total_principal_minor":principal.to_string(),
        "total_interest_minor":schedule.total_interest.to_string(),
        "total_payment_minor":(principal+i128::from(schedule.total_interest)).to_string(),
        "rows":schedule.rows.iter().map(installment).collect::<Vec<_>>()
    })
}

fn loans(db: &Connection, options: &Options) -> QueryResult<Value> {
    let mut metadata = BTreeMap::new();
    let accounts = projected_accounts(db, options.confirmed, &mut metadata)?;
    if options.confirmed && accounts.is_empty() && !plutus_ledger::accounts(db)?.is_empty() {
        return Err(InvalidLoan("Confirmed projection is unavailable".into()).into());
    }
    let mut accounts = accounts
        .iter()
        .filter(|a| a.category == "liability" && a.subtype == "贷款");
    let command = options.loan_cmd.as_deref().ok_or("Missing loan command")?;
    if command == "list" {
        return Ok(
            json!({"loans":accounts.filter(|a| options.archived || !a.archived)
            .map(loan_summary).collect::<Vec<_>>()}),
        );
    }
    let account = accounts
        .find(|a| Some(&a.id) == options.account.as_ref())
        .ok_or_else(|| {
            InvalidLoan(if options.confirmed {
                "Loan is unavailable in the confirmed projection".into()
            } else {
                "Unknown loan ID".into()
            })
        })?;
    let Some(profile) = &account.loan else {
        if command == "show" {
            return Ok(
                json!({"actual":loan_summary(account), "forecast":null, "assumptions":null}),
            );
        }
        return Err(InvalidLoan("Loan terms are unavailable".into()).into());
    };
    let terms = Loan {
        principal: account.balance,
        ..profile.terms.clone()
    };
    let schedule = || {
        if terms.principal == 0 && terms.periods == 0 {
            return Ok(Schedule {
                rows: Vec::new(),
                total_interest: 0,
            });
        }
        loan::schedule(&terms).map_err(|e| InvalidLoan(e.to_string()))
    };
    let result = match command {
        "show" => {
            let plan = schedule()?;
            let mut actual = loan_summary(account);
            actual["terms"] = loan_terms(&terms);
            actual["checkpoint"] = json!({
                "last_checked_at":account.checked_at,
                "revision":account.revision
            });
            json!({
                "actual":actual, "forecast":{
                    "next_installment":plan.rows.first().map(installment),
                    "payoff_date":plan.rows.last().map(|row|row.due),
                    "remaining_interest_minor":plan.total_interest.to_string()
                },
                "assumptions":{
                    "annual_rate_ppm":terms.annual_rate_ppm, "rate_changes":terms.changes,
                    "interest_basis":"annual_rate_divided_by_12",
                    "checkpoint":"verified_principal"
                }
            })
        }
        "schedule" => {
            let plan = schedule()?;
            let matching = plan
                .rows
                .iter()
                .filter(|row| within(row.due, options))
                .map(installment)
                .collect::<Vec<_>>();
            json!({"id":account.id,"rows":matching,"total_interest_minor":plan.total_interest.to_string()})
        }
        "history" => {
            let mut events = Vec::new();
            for event in &profile.events {
                if within(NaiveDate::parse_from_str(&event.date, "%Y-%m-%d")?, options) {
                    events.push(json!({
                        "id":event.id,"kind":event.kind,"date":event.date,"before":event.before.as_ref().map(loan_terms),
                        "after":loan_terms(&event.after),"principal_minor":event.principal.to_string(),
                        "interest_minor":event.interest.to_string(),"fee_minor":event.fee.to_string(),
                        "debit_minor":event.debit.to_string(),"strategy":event.strategy,"card":event.card,
                        "card_balance_minor":event.card_balance.map(|n| n.to_string()),"corrects":event.corrects,
                        "regular":event.regular,"linked":event.linked
                    }));
                }
            }
            json!({"id":account.id,"events":events})
        }
        "simulate" => {
            let strategy = options.strategy.ok_or("Missing strategy")?;
            let mut simulations = Vec::new();
            for &amount in &options.amounts {
                let scenario = Scenario {
                    amount,
                    fee: options.fee,
                    after_period: options.after_period,
                    strategy,
                };
                let simulation =
                    loan::simulate(&terms, &scenario).map_err(|e| InvalidLoan(e.to_string()))?;
                let mut revised = schedule_summary(&simulation.revised);
                if simulation.updated.is_none() && scenario.after_period > 0 {
                    let baseline = schedule()?;
                    revised["payoff_date"] =
                        json!(baseline.rows[scenario.after_period as usize - 1].due);
                }
                simulations.push(json!({
                    "amount_minor":amount.to_string(),"fee_minor":scenario.fee.to_string(),
                    "strategy":strategy,"after_period":scenario.after_period,
                    "baseline":schedule_summary(&simulation.baseline),"revised":revised,
                    "updated_terms":simulation.updated.as_ref().map(loan_terms),
                    "net_saving_minor":simulation.net_saving.to_string(),
                    "cash_required_minor":simulation.cash_required.to_string()
                }));
            }
            json!({"id":account.id,"simulations":simulations})
        }
        _ => return Err("Unknown loan command".into()),
    };
    Ok(result)
}

fn expenses(db: &Connection, year: i32) -> QueryResult<Value> {
    let mut output = cashflow(db, year)?;
    let accounts = plutus_ledger::accounts(db)?;
    let monthly = loan::monthly(&accounts, i64::from(year))?;
    let replaced = loan::replacements(&accounts);
    let items = output["items"]
        .as_array_mut()
        .ok_or("Missing planned items")?;
    let mut expenses = 0i128;
    for item in items.iter_mut().filter(|item| item["kind"] != "income") {
        let id = item["id"].as_str().ok_or("Missing item ID")?;
        let start = item["start_month"].as_i64().ok_or("Missing start month")?;
        let end = if item["frequency"] == "monthly" {
            item["end_month"].as_i64().ok_or("Missing end month")?
        } else {
            12
        };
        // Annual plans have no payment month, so a replacement effective
        // in any month of the year replaces the single annual item.
        let first = if item["frequency"] == "monthly" {
            start
        } else {
            end
        };
        let occurrences = (first..=end)
            .filter(|&month| {
                replaced
                    .get(id)
                    .is_none_or(|cutoff| format!("{year:04}-{month:02}").as_str() < *cutoff)
            })
            .count();
        let amount = item["amount_minor"]
            .as_str()
            .ok_or("Missing amount")?
            .parse::<i128>()?;
        let total = amount * occurrences as i128;
        item["occurrences"] = json!(occurrences);
        item["annual_amount_minor"] = json!(total.to_string());
        expenses += total;
    }
    let loan_total: i128 = monthly.iter().map(|row| i128::from(row.amount)).sum();
    let income = output["estimated_income_minor"]
        .as_str()
        .ok_or("Missing income")?
        .parse::<i128>()?;
    expenses += loan_total;
    output["loan_monthly"] = json!(monthly.iter().map(|row| json!({
        "account_id":row.account_id,"name":row.name,"month":row.month,"amount_minor":row.amount.to_string(),
        "replacement":row.replacement
    })).collect::<Vec<_>>());
    output["loan_annual_total_minor"] = json!(loan_total.to_string());
    output["estimated_expense_minor"] = json!(expenses.to_string());
    output["estimated_surplus_minor"] = json!((income - expenses).to_string());
    Ok(output)
}

fn execute(db: &Connection, options: &Options) -> QueryResult<Value> {
    let version: String = db.query_row(
        "SELECT value FROM schema_meta WHERE key='schema_version'",
        [],
        |r| r.get(0),
    )?;
    let ledger_count: i64 = db.query_row("SELECT count(*) FROM ledger", [], |r| r.get(0))?;
    if !matches!(version.as_str(), "3-draft" | "4-loans") || ledger_count != 1 {
        return Err("Expected one compatible ledger".into());
    }
    let mut output = status(db)?;
    let data = match options.command.as_str() {
        "status" | "sync-status" => {
            json!({"status":output,"network_access":false,"read_only":true})
        }
        "accounts" | "summary" | "investments" => account_query(db, options)?,
        "history" => history(db, options)?,
        "cashflow" => cashflow(db, options.year.ok_or("Missing year")?)?,
        "expenses" => expenses(db, options.year.ok_or("Missing year")?)?,
        "loans" => loans(db, options)?,
        "policies" => json!({"policies":rows(db,
            "SELECT id,name,type,company,insured_text,coverage_minor,premium_minor,frequency,start_date,
             end_date,next_due_date,status,linked_account_id,note FROM policy ORDER BY next_due_date,id",[])?}),
        _ => return Err("Unknown command".into()),
    };
    output["local_read_at"] = json!(Utc::now().to_rfc3339());
    output["schema_version"] = json!(version);
    output["projection"] = json!(if options.confirmed {
        "confirmed"
    } else {
        "working"
    });
    output["is_provisional"] = json!(
        !options.confirmed && (output["pending_count"] != 0 || output["conflict_count"] != 0)
    );
    output["data"] = data;
    Ok(output)
}

fn run() -> Result<Value, (u8, String)> {
    let options = parse().map_err(|msg| (2, msg.to_owned()))?;
    let unavailable = || (3, "Local ledger not found or unreadable".to_owned());
    let incompatible = (4, "Database format is unsupported or damaged".to_owned());
    let database = match &options.database {
        Some(path) => path.clone(),
        None => {
            let home = PathBuf::from(env::var_os("HOME").ok_or_else(unavailable)?);
            Location::mac(&home)
                .active_dir()
                .map_err(|_| unavailable())?
                .join(DATABASE)
        }
    };
    if !database.is_file() {
        return Err(unavailable());
    }
    let mut db = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| unavailable())?;
    db.busy_timeout(Duration::from_secs(3))
        .map_err(|_| unavailable())?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(|_| unavailable())?;
    let tx = db.transaction().map_err(|_| unavailable())?;
    execute(&tx, &options).map_err(|err| {
        if let Some(err) = err.downcast_ref::<InvalidLoan>() {
            (2, err.to_string())
        } else {
            incompatible
        }
    })
}

fn main() -> ExitCode {
    if env::args_os().skip(1).any(|v| v == "--help" || v == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run() {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err((code, message)) => {
            eprintln!("{}", json!({"error":{"code":code,"message":message}}));
            ExitCode::from(code)
        }
    }
}
