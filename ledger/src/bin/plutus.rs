//! Read-only queries over one consistent local ledger snapshot.
use chrono::{NaiveDate, Utc};
use plutus_ledger::{
    storage::{Location, DATABASE},
    valuation, Account, Holding,
};
use rusqlite::{types::ValueRef, Connection, OpenFlags, Params};
use serde_json::{json, Value};
use std::{collections::BTreeMap, env, path::PathBuf, process::ExitCode, time::Duration};

const USAGE: &str =
    "plutus <status|sync-status|accounts|summary|history|investments|cashflow|expenses|policies>
  [--database PATH] [--json] [--projection working|confirmed]
  accounts: [--include-archived]
  history: [--account ID] [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--include-superseded]
  cashflow, expenses: --year YYYY
  Confirmed projection is available for status, accounts, summary and history.";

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
            "--include-archived" if command == "accounts" => options.archived = true,
            "--include-superseded" if command == "history" => options.superseded = true,
            "--account" if command == "history" => options.account = Some(value()?),
            "--from" | "--to" if command == "history" => {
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
    if cashflow && options.year.is_none()
        || matches!((options.from,options.to),(Some(start),Some(end)) if start>end)
        || options.confirmed && (cashflow || matches!(command, "investments" | "policies"))
    {
        return Err(USAGE);
    }
    options.database = database;
    Ok(options)
}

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

fn account_query(db: &Connection, options: &Options) -> QueryResult<Value> {
    let mut metadata = BTreeMap::new();
    let mut accounts: Vec<Account> = if options.confirmed {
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
        accounts
    } else {
        if options.command != "summary" {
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
        plutus_ledger::accounts(db)?
    };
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

fn execute(db: &Connection, options: &Options) -> QueryResult<Value> {
    let version: String = db.query_row(
        "SELECT value FROM schema_meta WHERE key='schema_version'",
        [],
        |r| r.get(0),
    )?;
    let ledger_count: i64 = db.query_row("SELECT count(*) FROM ledger", [], |r| r.get(0))?;
    if version != "3-draft" || ledger_count != 1 {
        return Err("Expected one compatible ledger".into());
    }
    let mut output = status(db)?;
    let data = match options.command.as_str() {
        "status" | "sync-status" => {
            json!({"status":output,"network_access":false,"read_only":true})
        }
        "accounts" | "summary" | "investments" => account_query(db, options)?,
        "history" => history(db, options)?,
        "cashflow" | "expenses" => cashflow(db, options.year.ok_or("Missing year")?)?,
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

fn run() -> Result<Value, (u8, &'static str)> {
    let options = parse().map_err(|msg| (2, msg))?;
    let unavailable = (3, "Local ledger not found or unreadable");
    let incompatible = (4, "Database format is unsupported or damaged");
    let database = match &options.database {
        Some(path) => path.clone(),
        None => {
            let home = PathBuf::from(env::var_os("HOME").ok_or(unavailable)?);
            Location::mac(&home)
                .active_dir()
                .map_err(|_| unavailable)?
                .join(DATABASE)
        }
    };
    if !database.is_file() {
        return Err(unavailable);
    }
    let mut db = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| unavailable)?;
    db.busy_timeout(Duration::from_secs(3))
        .map_err(|_| unavailable)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(|_| unavailable)?;
    let tx = db.transaction().map_err(|_| unavailable)?;
    execute(&tx, &options).map_err(|_| incompatible)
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
