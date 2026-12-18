use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Fixture {
    path: PathBuf,
    writer: Connection,
}

impl Fixture {
    fn new() -> Self {
        let dir = env::temp_dir().join(format!("plutus-cli-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("ledger.sqlite");
        let writer = plutus_ledger::open(&path).unwrap();
        Self { path, writer }
    }

    fn run(&self, args: &[&str]) -> Value {
        invoke(&self.path, args, 0)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path.parent().unwrap());
    }
}

fn invoke(path: &Path, args: &[&str], code: i32) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_plutus"))
        .args(args)
        .arg("--database")
        .arg(path)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    if code == 0 {
        assert!(result.stderr.is_empty());
        serde_json::from_slice(&result.stdout).unwrap()
    } else {
        assert!(result.stdout.is_empty());
        let error: Value = serde_json::from_slice(&result.stderr).unwrap();
        assert_eq!(error["error"]["code"], code);
        error
    }
}

fn account(id: &str, category: &str, subtype: &str, amount: i64) -> Value {
    json!({"account":{
        "id":id,"category":category,"subtype":subtype,"balance":amount,
        "name":id,"institution":"银行","note":"","revision":0,
        "mode":"simple","archived":false,"cash":null,"holdings":[],"deposits":[],"checked_at":null
    },"reason":"创建账户","checked":false})
}

#[test]
fn read_only_snapshot_distinguishes_pending_and_confirmed_balances() {
    let mut f = Fixture::new();
    let cash = account("bank", "liquid", "储蓄卡", 8_600_000);
    let changes = json!([
        cash,
        account("loan", "liability", "信用卡", 3_000_000),
        account("fund", "investment", "基金", 14_200_000)
    ]);
    plutus_ledger::save(&mut f.writer, changes, "batch").unwrap();
    let mut confirmed = cash;
    confirmed["account"]["balance"] = json!(1000);
    f.writer.execute("INSERT INTO confirmed_record(entity_type,entity_id,server_version,payload_json,confirmed_at)
        VALUES('account','bank','v1',?1,'2026-01-01T00:00:00Z')",[confirmed.to_string()]).unwrap();

    let before = fs::read(&f.path).unwrap();
    let changes = f.writer.total_changes();
    let working = f.run(&["summary"]);
    assert_eq!(working["is_provisional"], true);
    assert_eq!(working["data"]["total_assets_minor"], "22800000");
    assert_eq!(working["data"]["net_worth_minor"], "19800000");
    assert_eq!(working["data"]["institutions"][0]["net_minor"], "19800000");
    assert_eq!(
        f.run(&["summary", "--projection", "confirmed"])["data"]["net_worth_minor"],
        "1000"
    );
    let confirmed = f.run(&["accounts", "--projection", "confirmed"]);
    assert_eq!(confirmed["data"]["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(confirmed["data"]["accounts"][0]["demand_minor"], "1000");
    assert_eq!(
        f.run(&["history", "--account", "bank"])["data"]["balance_events"][0]["after_minor"],
        "8600000"
    );
    assert_eq!(f.run(&["status"])["data"]["read_only"], true);
    assert_eq!(f.writer.total_changes(), changes);
    assert_eq!(fs::read(&f.path).unwrap(), before);
    f.writer
        .execute_batch("BEGIN IMMEDIATE;UPDATE account SET balance_minor=0 WHERE id='bank';")
        .unwrap();
    assert_eq!(f.run(&["summary"])["data"]["net_worth_minor"], "19800000");
    f.writer.execute_batch("COMMIT").unwrap();
    assert_eq!(f.run(&["summary"])["data"]["net_worth_minor"], "11200000");
}

#[test]
fn valuations_preserve_fractional_grams_and_missing_costs() {
    let mut f = Fixture::new();
    let mut gold = account("gold", "investment", "贵金属", 18_800_000);
    gold["account"]["mode"] = json!("detail");
    gold["account"]["cash"] = json!(366_000);
    gold["account"]["holdings"] = json!([
        {"id":"gold1","name":"黄金","code":"","subtype":"贵金属","quantity":"50.5","cost_price":"600","current_price":"680"},
        {"id":"fund1","name":"基金","code":"","subtype":"基金","quantity":"100000","cost_price":null,"current_price":"1.50"}
    ]);
    plutus_ledger::save(&mut f.writer, json!([gold]), "add-investment").unwrap();
    let data = f.run(&["investments"]);
    let holdings = &data["data"]["investments"][0]["account"]["holdings"];
    assert_eq!(holdings[0]["market_value_minor"], "3434000");
    assert_eq!(holdings[0]["profit_minor"], "404000");
    assert!(holdings[1]["profit_minor"].is_null());
    assert_eq!(data["data"]["holding_coverage_count"], 1);
    assert!(data["data"]["cumulative_profit_minor"].is_null());
    invoke(&f.path, &["investments", "--projection", "confirmed"], 2);
}

#[test]
fn year_scope_and_history_use_ledger_calendar() {
    let mut f = Fixture::new();
    plutus_ledger::save(
        &mut f.writer,
        json!([account("home", "fixed_asset", "房产", 0)]),
        "add-home",
    )
    .unwrap();
    f.writer.execute_batch("
      INSERT INTO annual_plan(id,ledger_id,year) VALUES('year','main',2026);
      INSERT INTO plan_item(id,plan_id,name,kind,amount_minor,frequency,start_month,end_month) VALUES
      ('a','year','rent','stable',100000,'monthly',4,9),
      ('b','year','rent','stable',120000,'monthly',10,12),
      ('c','year','subscription','stable',60000,'annual',1,12);
      UPDATE balance_change SET recorded_at='2026-11-30T17:01:00Z';").unwrap();
    assert_eq!(
        f.run(&["cashflow", "--year", "2026"])["data"]["estimated_expense_minor"],
        "1020000"
    );
    assert_eq!(
        f.run(&["expenses", "--year", "2027"])["data"]["estimated_expense_minor"],
        "0"
    );
    let history = f.run(&["history", "--from", "2026-12-01", "--to", "2026-12-01"]);
    assert_eq!(
        history["data"]["balance_events"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        f.run(&["history", "--to", "2026-11-30"])["data"]["balance_events"],
        json!([])
    );
    assert!(f.run(&["summary"])["data"]["liability_ratio"].is_null());
}

#[test]
fn invalid_requests_never_create_or_upgrade_a_database() {
    let f = Fixture::new();
    let missing = f.path.with_extension("missing");
    invoke(&missing, &["summary"], 3);
    assert!(!missing.exists());
    invoke(&f.path, &["history", "--from", "2026-02-29"], 2);
    invoke(&f.path, &["accounts", "--projection", "unknown"], 2);
    f.writer
        .execute("UPDATE schema_meta SET value='future'", [])
        .unwrap();
    invoke(&f.path, &["status"], 4);
}

#[test]
fn loans_report_working_terms_schedule_simulations_and_linked_expenses() {
    let mut f = Fixture::new();
    let mut mortgage = account("mortgage", "liability", "贷款", 120_000);
    let terms = json!({
        "principal":120_000,"periods":12,"annual_rate_ppm":0,"method":"EqualPrincipal",
        "next_due":"2027-01-31","contract_day":31,"regular_amount":null,"changes":[]
    });
    mortgage["checked"] = json!(true);
    mortgage["account"]["loan"] = json!({
        "kind":"房贷","terms":terms,"linked":true,"card":null,"pending":false,
        "events":[{
            "id":"0aa05281-640e-41d5-bd98-c4b109870a75","kind":"open","date":"2027-01-01",
            "before":null,"after":terms,"principal":0,"interest":0,"fee":0,"debit":0,"strategy":null,
            "card":null,"card_balance":null,"corrects":null,"regular":false
        }],
        "replacement":"manual","linked_from":"2027-01"
    });
    f.writer
        .execute_batch(
            "
      INSERT INTO annual_plan(id,ledger_id,year) VALUES('year','main',2027);
      INSERT INTO plan_item(id,plan_id,name,kind,amount_minor,frequency,start_month,end_month)
      VALUES('manual','year','mortgage','stable',13000,'monthly',1,12);",
        )
        .unwrap();
    plutus_ledger::save(&mut f.writer, json!([mortgage]), "mortgage-add").unwrap();

    let before = fs::read(&f.path).unwrap();
    let data = f.run(&["loans", "list"]);
    assert_eq!(data["data"]["loans"][0]["principal_minor"], "120000");
    let shown = f.run(&["loans", "show", "mortgage"]);
    assert_eq!(
        shown["data"]["forecast"]["next_installment"]["payment_minor"],
        "10000"
    );
    assert_eq!(shown["data"]["forecast"]["payoff_date"], "2027-12-31");
    let plan = f.run(&[
        "loans",
        "schedule",
        "mortgage",
        "--from",
        "2027-02-28",
        "--to",
        "2027-02-28",
    ]);
    let rows = plan["data"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["number"], 2);
    assert_eq!(rows[0]["closing_minor"], "100000");
    let history = f.run(&[
        "loans",
        "history",
        "mortgage",
        "--from",
        "2027-01-01",
        "--to",
        "2027-01-01",
    ]);
    assert_eq!(history["data"]["events"][0]["kind"], "open");
    let amounts = f.run(&[
        "loans",
        "simulate",
        "mortgage",
        "--amount",
        "100",
        "--amount",
        "200.01",
        "--strategy",
        "shorten",
        "--fee",
        "0.03",
    ]);
    let variants = amounts["data"]["simulations"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0]["baseline"]["total_principal_minor"], "120000");
    assert_eq!(variants[1]["baseline"]["total_principal_minor"], "120000");
    assert_eq!(variants[0]["revised"]["periods"], 11);
    assert_eq!(variants[1]["revised"]["periods"], 10);
    assert_eq!(variants[1]["cash_required_minor"], "20004");
    assert_eq!(variants[1]["net_saving_minor"], "-3");

    let expenses = f.run(&["expenses", "--year", "2027"]);
    assert_eq!(
        expenses["data"]["loan_monthly"].as_array().unwrap().len(),
        12
    );
    assert_eq!(expenses["data"]["estimated_expense_minor"], "120000");
    assert_eq!(expenses["data"]["items"][0]["occurrences"], 0);
    invoke(
        &f.path,
        &["loans", "show", "mortgage", "--projection", "confirmed"],
        2,
    );
    invoke(&f.path, &["loans", "show", "missing"], 2);
    for amount in ["0", "1.001", "-1", "1200.01"] {
        invoke(
            &f.path,
            &[
                "loans",
                "simulate",
                "mortgage",
                "--amount",
                amount,
                "--strategy",
                "shorten",
            ],
            2,
        );
    }
    assert_eq!(fs::read(&f.path).unwrap(), before);
    let confirmed = account("mortgage", "liability", "贷款", 150_000);
    f.writer.execute(
        "INSERT INTO confirmed_record(entity_type,entity_id,server_version,payload_json,confirmed_at)
         VALUES('account','mortgage','v1',?1,'2026-12-31T00:00:00Z')",
        [confirmed.to_string()]
    ).unwrap();
    let confirmed = f.run(&["loans", "show", "mortgage", "--projection", "confirmed"]);
    assert_eq!(confirmed["data"]["actual"]["principal_minor"], "150000");
    assert_eq!(confirmed["data"]["actual"]["status"], "balance_only");
    assert!(confirmed["data"]["forecast"].is_null());
    invoke(
        &f.path,
        &["loans", "schedule", "mortgage", "--projection", "confirmed"],
        2,
    );
}
