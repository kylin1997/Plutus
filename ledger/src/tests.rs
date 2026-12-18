use super::*;
use std::path::Path;

fn card() -> Value {
    json!({
        "id":"card","name":"工资卡","revision":0,"category":"liquid","subtype":"储蓄卡",
        "institution":" 招商银行 ","note":"","archived":false,"checked_at":null,"mode":"simple",
        "balance":8_600_000,"cash":null,"holdings":[],
        "deposits":[{"id":"term","name":"定期","principal":3_000_000,"start":"2026-01-01",
        "due":"2027-01-01","rate":"","estimated":null,"renew":false,"remind":true}]
    })
}

fn change(account: Value, reason: &str, checked: bool) -> Value {
    json!({"account":account,"reason":reason,"checked":checked})
}

fn memory() -> Connection {
    open(Path::new(":memory:")).unwrap()
}

#[test]
fn offline_retry_reopen_and_correction() {
    let file = std::env::temp_dir().join(format!("{}.sqlite", Uuid::new_v4()));
    let mut db = open(&file).unwrap();
    let create = json!([change(card(), "新建账户", false)]);
    save(&mut db, create.clone(), "add").unwrap();
    drop(db);
    let mut db = open(&file).unwrap();
    save(&mut db, create, "add").unwrap();
    let first = snapshot(&db).unwrap();
    assert_eq!(first["pending"], 1);
    assert_eq!(first["accounts"][0]["institution"], "招商银行");
    assert!(first["accounts"][0]["checked_at"].is_null());
    let mut account = first["accounts"][0].clone();
    account["balance"] = json!(8_800_000);
    let update = json!([change(account, "更正余额", true)]);
    assert!(save(&mut db, update.clone(), "add").is_err());
    save(&mut db, update.clone(), "update").unwrap();
    assert!(save(&mut db, update, "stale").is_err());
    let current = snapshot(&db).unwrap();
    assert_eq!(current["pending"], 2);
    assert_eq!(current["accounts"][0]["revision"], 2);
    assert_eq!(current["history"].as_array().unwrap().len(), 2);
    assert_eq!(current["history"][0]["before"], 8_600_000);
    assert_eq!(current["history"][0]["after"], 8_800_000);
    assert_eq!(
        current["accounts"][0]["checked_at"],
        current["history"][0]["at"]
    );
    drop(db);
    std::fs::remove_file(file).unwrap();
}

#[test]
fn failed_batch_is_atomic() {
    let mut db = memory();
    let mut invalid = card();
    invalid["id"] = json!("broken");
    invalid["category"] = json!("investment");
    let edits = json!([
        change(card(), "新建账户", false),
        change(invalid, "新建账户", false)
    ]);
    assert!(save(&mut db, edits, "invalid").is_err());
    assert_eq!(
        snapshot(&db).unwrap(),
        json!({"accounts":[],"expenses":[],"history":[],"pending":0,"loan_replacements":{},"schedules":{},"loan_months":[]})
    );
    let mut negative = card();
    negative["balance"] = json!(2_999_999);
    assert!(save(
        &mut db,
        json!([change(negative, "新建账户", false)]),
        "negative"
    )
    .is_err());
}

#[test]
fn partial_withdrawal_and_already_credited_interest() {
    let mut db = memory();
    save(&mut db, json!([change(card(), "新建账户", false)]), "add").unwrap();
    let mut next = snapshot(&db).unwrap()["accounts"][0].clone();
    next["deposits"][0]["principal"] = json!(2_000_000);
    next["balance"] = json!(8_605_000);
    let mut withdrawal = change(next, "部分支取", false);
    withdrawal["settlement"] = json!({"id":"term","principal":1_000_000,"interest":5_000,"included":false,"mode":"withdraw"});
    save(&mut db, json!([withdrawal]), "partial").unwrap();
    let mut current = snapshot(&db).unwrap()["accounts"][0].clone();
    assert_eq!(current["balance"], 8_605_000);
    assert_eq!(current["deposits"][0]["principal"], 2_000_000);
    assert!(current["checked_at"].is_null());
    current["deposits"] = json!([]);
    let mut close = change(current, "取回", false);
    close["settlement"] = json!({"id":"term","principal":2_000_000,"interest":12_000,"included":true,"mode":"withdraw"});
    assert!(save(&mut db, json!([close]), "close").is_err());
    close["account"]["balance"] = json!(6_605_000);
    save(&mut db, json!([close]), "close").unwrap();
    assert_eq!(snapshot(&db).unwrap()["accounts"][0]["deposits"], json!([]));
    assert_eq!(snapshot(&db).unwrap()["accounts"][0]["balance"], 6_605_000);
    let interest: i64 = db
        .query_row(
            "SELECT interest_minor FROM term_deposit WHERE closed_at IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(interest, 12_000);
}

#[test]
fn holding_values_use_exact_rounding_and_no_double_counting() {
    assert_eq!(valuation("0.5", "0.01").unwrap(), 1);
    assert_eq!(valuation("50.5", "680").unwrap(), 3_434_000);
    assert!(valuation("-1", "999").is_err());
    assert!(valuation("9999999999.99999999", "9999999999.99999999").is_err());
    let mut db = memory();
    let mut account = card();
    account["deposits"] = json!([]);
    account["category"] = json!("investment");
    account["subtype"] = json!("基金");
    account["mode"] = json!("detail");
    account["cash"] = json!(366_000);
    account["holdings"] = json!([
        {"id":"fund","name":"基金","subtype":"基金","code":"","quantity":"30000","current_price":"5","cost_price":null},
        {"id":"gold","name":"黄金","subtype":"贵金属","code":"","quantity":"50.5","current_price":"680","cost_price":"600"}
    ]);
    assert!(save(
        &mut db,
        json!([change(account.clone(), "新建账户", false)]),
        "bad"
    )
    .is_err());
    account["balance"] = json!(18_800_000);
    save(&mut db, json!([change(account, "新建账户", false)]), "good").unwrap();
    let saved = snapshot(&db).unwrap()["accounts"][0].clone();
    assert_eq!(saved["balance"], 18_800_000);
    assert!(saved["holdings"][0]["cost_price"].is_null());
}

#[test]
fn fixed_expenses_split_atomic_periods_and_keep_tombstone_revision() {
    let mut db = memory();
    let mut fee = json!({"id":"fee","revision":0,"name":"月费","year":2026,"start":4,"end":12,
        "amount":100_000,"frequency":"monthly","deleted":false});
    save(&mut db, json!([{"expense":fee}]), "start").unwrap();
    fee["revision"] = json!(1);
    fee["end"] = json!(9);
    let next = json!({"id":"raise","revision":0,"name":"月费","year":2026,"start":10,"end":12,
        "amount":120_000,"frequency":"monthly","deleted":false});
    save(&mut db, json!([{"expense":fee},{"expense":next}]), "split").unwrap();
    let annual: i64 = db
        .query_row("SELECT amount_minor FROM annual_plan_totals", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(annual, 960_000);
    let before = snapshot(&db).unwrap();
    assert_eq!(before["history"], json!([]));
    assert_eq!(before["expenses"][0]["revision"], 2);
    fee["revision"] = json!(2);
    fee["deleted"] = json!(true);
    save(&mut db, json!([{"expense":fee}]), "remove").unwrap();
    assert!(save(&mut db, json!([{"expense":fee}]), "duplicate").is_err());
    assert_eq!(
        snapshot(&db).unwrap()["expenses"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn export_and_restore_preserves_history_without_replaying_operations() {
    let mut db = memory();
    save(&mut db, json!([change(card(), "新建账户", false)]), "open").unwrap();
    let mut corrected = snapshot(&db).unwrap()["accounts"][0].clone();
    corrected["balance"] = json!(8_500_000);
    save(
        &mut db,
        json!([change(corrected, "更正余额", true)]),
        "correct",
    )
    .unwrap();
    let mut next = snapshot(&db).unwrap()["accounts"][0].clone();
    next["deposits"][0]["principal"] = json!(2_000_000);
    next["balance"] = json!(8_505_000);
    let mut withdrawal = change(next, "部分支取", false);
    withdrawal["settlement"] = json!({"id":"term","principal":1_000_000,"interest":5_000,"included":false,"mode":"withdraw"});
    save(&mut db, json!([withdrawal]), "partial").unwrap();

    let backup: Value = serde_json::from_slice(&export(&db, "json").unwrap()).unwrap();
    assert_eq!(backup["pending_count"], 3);
    assert_eq!(backup["conflict_count"], 0);
    let ledger = &backup["ledger"];
    let mut restored = memory();
    let mut account = ledger["accounts"][0].clone();
    account["revision"] = json!(0);
    let changes = json!([{"account":account,"reason":"导入账户","checked":false,"history":ledger["history"]}]);
    validate_import(&mut restored, changes.clone()).unwrap();
    assert_eq!(snapshot(&restored).unwrap()["accounts"], json!([]));
    for (key, value) in [
        ("at", json!("bad")),
        ("after", json!(-1)),
        ("account_id", json!("other")),
        ("id", ledger["history"][1]["id"].clone()),
    ] {
        let mut invalid = changes.clone();
        invalid[0]["history"][0][key] = value;
        assert!(validate_import(&mut restored, invalid.clone()).is_err());
        assert!(save(&mut restored, invalid, "bad").is_err());
    }
    save(&mut restored, changes.clone(), "restore").unwrap();
    assert!(validate_import(&mut restored, changes).is_err());
    let after = snapshot(&restored).unwrap();
    assert_eq!(after["pending"], 1);
    assert_eq!(after["accounts"][0]["checked_at"], account["checked_at"]);
    assert_eq!(after["accounts"][0]["deposits"], account["deposits"]);
    assert_eq!(
        &after["history"].as_array().unwrap()[1..],
        ledger["history"].as_array().unwrap()
    );
    assert_eq!(after["history"][1]["settlement"]["interest"], 5000);
    assert_eq!(after["history"][2]["kind"], "correction");
    let payload: String = restored
        .query_row("SELECT payload_json FROM local_operation", [], |r| r.get(0))
        .unwrap();
    assert!(!payload.contains("history"));
}

#[test]
fn csv_preserves_cents_quotes_and_escapes_formula_names() {
    let mut db = memory();
    let mut account = card();
    account["name"] = json!("=a,\"b\"");
    account["balance"] = json!(8_600_001);
    save(&mut db, json!([change(account, "open", false)]), "add").unwrap();
    assert_eq!(
        String::from_utf8(export(&db, "csv").unwrap()).unwrap(),
        "\"'=a,\"\"b\"\"\",liquid,储蓄卡,86000.01\r\n"
    );
    assert!(export(&db, "xls").is_err());
}
