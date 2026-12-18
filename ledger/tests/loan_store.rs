use plutus_ledger::{accounts, export, loan, open, save, snapshot, validate_import};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;

fn account(id: &str, category: &str, subtype: &str, balance: i64) -> Value {
    json!({
        "id": id, "name": id, "category": category, "subtype": subtype,
        "balance": balance, "revision": 0, "institution": "", "note": "",
        "archived": false, "checked_at": null, "mode": "simple", "cash": null,
        "holdings": [], "deposits": []
    })
}

fn change(account: Value) -> Value {
    json!({"account": account, "reason":"贷款核对", "checked":true})
}

fn current(db: &Connection, id: &str) -> Value {
    let data = snapshot(db).unwrap();
    data["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|account| account["id"] == id)
        .unwrap()
        .clone()
}

fn terms(principal: i64, periods: u32, next_due: &str) -> Value {
    json!({
        "principal":principal, "periods":periods, "next_due":next_due, "contract_day":31,
        "annual_rate_ppm":60_000, "method":"EqualPrincipal", "regular_amount":null, "changes":[]
    })
}

fn event(id: &str, kind: &str, date: &str, before: Value, after: Value) -> Value {
    json!({
        "id":id, "kind":kind, "date":date, "before":before, "after":after,
        "principal":0, "interest":0, "fee":0, "debit":0, "strategy":null,
        "card":null, "card_balance":null, "corrects":null, "regular":false
    })
}

fn append(account: &mut Value, event: Value) {
    account["balance"] = event["after"]["principal"].clone();
    account["loan"]["terms"] = event["after"].clone();
    account["loan"]["events"]
        .as_array_mut()
        .unwrap()
        .insert(0, event);
}

fn populated() -> Connection {
    let mut db = open(Path::new(":memory:")).unwrap();

    let mut card = account("card", "liquid", "储蓄卡", 35_000_000);
    card["deposits"] = json!([{
        "id":"deposit", "name":"定期", "principal":5_000_000, "start":"2027-01-01",
        "due":"2028-01-01", "rate":"2", "estimated":null, "renew":false, "remind":false
    }]);
    save(&mut db, json!([change(card)]), "open-card").unwrap();

    let mut opening = account("mortgage", "liability", "贷款", 68_000_000);
    let initial = terms(68_000_000, 240, "2027-01-31");
    opening["loan"] = json!({
        "kind":"房贷", "terms":initial, "linked":true, "card":"card", "pending":false,
        "events":[event("open-loan", "open", "2027-01-01", Value::Null, initial.clone())],
        "replacement":null, "linked_from":"2027-01"
    });
    save(&mut db, json!([change(opening)]), "create-mortgage").unwrap();
    db
}

#[test]
fn loan_and_card_save_together_and_stale_members_leave_no_changes() {
    let mut db = populated();
    let mut mortgage = current(&db, "mortgage");
    let mut card = current(&db, "card");
    let mut prepay = event(
        "prepay-loan",
        "prepay",
        "2027-01-05",
        mortgage["loan"]["terms"].clone(),
        terms(58_000_000, 240, "2027-01-31"),
    );
    prepay["principal"] = json!(10_000_000);
    prepay["interest"] = json!(12_855);
    prepay["debit"] = json!(10_012_855);
    prepay["strategy"] = json!("Reduce");
    prepay["card"] = json!("card");
    prepay["card_balance"] = json!(19_987_145);
    append(&mut mortgage, prepay);
    card["balance"] = json!(24_987_145);

    let baseline = snapshot(&db).unwrap();
    let mut stale_card = card.clone();
    stale_card["revision"] = json!(0);
    let mut stale_loan = mortgage.clone();
    stale_loan["revision"] = json!(0);
    for batch in [
        json!([change(mortgage.clone()), change(stale_card)]),
        json!([change(card.clone()), change(stale_loan)]),
    ] {
        assert!(save(&mut db, batch, "stale").is_err());
        assert_eq!(snapshot(&db).unwrap(), baseline);
    }

    let original_deposit = card["deposits"].clone();
    let batch = json!([change(mortgage), change(card)]);
    save(&mut db, batch.clone(), "record-prepay").unwrap();
    let saved = snapshot(&db).unwrap();
    assert_eq!(current(&db, "card")["balance"], 24_987_145);
    assert_eq!(current(&db, "card")["deposits"], original_deposit);
    assert_eq!(current(&db, "mortgage")["balance"], 58_000_000);
    assert_eq!(
        current(&db, "mortgage")["loan"]["terms"]["next_due"],
        "2027-01-31"
    );
    save(&mut db, batch, "record-prepay").unwrap();
    assert_eq!(snapshot(&db).unwrap(), saved);
}

#[test]
fn linked_monthly_amounts_keep_verified_payment_after_close() {
    let mut db = open(Path::new(":memory:")).unwrap();
    let mut mortgage = account("mortgage", "liability", "贷款", 1_500_000);
    let initial = terms(1_500_000, 3, "2027-01-31");
    mortgage["loan"] = json!({
        "kind":"房贷", "terms":initial, "linked":true, "card":null, "pending":false,
        "events":[event("open-loan", "open", "2027-01-01", Value::Null, initial.clone())],
        "replacement":null, "linked_from":"2027-01"
    });
    save(&mut db, json!([change(mortgage)]), "create-mortgage").unwrap();
    let monthly = |db: &Connection| {
        loan::monthly(&accounts(db).unwrap(), 2027)
            .unwrap()
            .iter()
            .map(|month| (month.month, month.amount))
            .collect::<Vec<_>>()
    };
    assert_eq!(monthly(&db), [(1, 507_500), (2, 505_000), (3, 502_500)]);

    let mut mortgage = current(&db, "mortgage");
    let mut payment = event(
        "first-payment",
        "payment",
        "2027-01-31",
        mortgage["loan"]["terms"].clone(),
        terms(1_000_000, 2, "2027-02-28"),
    );
    payment["principal"] = json!(500_000);
    payment["interest"] = json!(8_000);
    payment["debit"] = json!(508_000);
    payment["regular"] = json!(true);
    payment["linked"] = json!(true);
    append(&mut mortgage, payment);
    save(&mut db, json!([change(mortgage)]), "payment").unwrap();
    assert_eq!(monthly(&db), [(1, 508_000), (2, 505_000), (3, 502_500)]);

    let mut mortgage = current(&db, "mortgage");
    let mut close = event(
        "closed-loan",
        "close",
        "2027-02-02",
        mortgage["loan"]["terms"].clone(),
        terms(0, 0, "2027-02-28"),
    );
    close["principal"] = json!(1_000_000);
    close["debit"] = json!(1_000_000);
    close["strategy"] = json!("Settle");
    let before_close = close["before"].clone();
    append(&mut mortgage, close);
    mortgage["archived"] = json!(true);
    save(&mut db, json!([change(mortgage)]), "close").unwrap();
    assert_eq!(monthly(&db), [(1, 508_000)]);

    let mut mortgage = current(&db, "mortgage");
    let mut restore = event(
        "restored-loan",
        "restore",
        "2027-02-03",
        mortgage["loan"]["terms"].clone(),
        before_close,
    );
    restore["corrects"] = json!("closed-loan");
    append(&mut mortgage, restore);
    mortgage["archived"] = json!(false);
    save(&mut db, json!([change(mortgage)]), "restore").unwrap();
    assert_eq!(monthly(&db), [(1, 508_000), (2, 505_000), (3, 502_500)]);
    assert_eq!(
        current(&db, "mortgage")["loan"]["events"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn loan_backup_preflight_and_restore_preserve_source_history_and_require_empty_ledger() {
    let mut source = populated();
    let backup: Value = serde_json::from_slice(&export(&source, "json").unwrap()).unwrap();
    assert_eq!(backup["version"], 2);
    let changes = Value::Array(
        backup["ledger"]["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|account| {
                let history: Vec<_> = backup["ledger"]["history"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|entry| entry["account_id"] == account["id"])
                    .collect();
                let mut account = account.clone();
                account["revision"] = json!(0);
                json!({"account":account, "reason":"导入账户", "checked":false, "history":history})
            })
            .collect(),
    );

    let mut restored = open(Path::new(":memory:")).unwrap();
    let empty = snapshot(&restored).unwrap();
    let loan_index = changes
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["account"]["id"] == "mortgage")
        .unwrap();
    let mut missing_card = changes.clone();
    missing_card
        .as_array_mut()
        .unwrap()
        .retain(|row| row["account"]["id"] != "card");
    let mut invalid_amount = changes.clone();
    invalid_amount[loan_index]["account"]["balance"] = json!(-1);
    let mut duplicate = changes.clone();
    duplicate
        .as_array_mut()
        .unwrap()
        .push(changes[loan_index].clone());
    let mut self_correction = changes.clone();
    self_correction[loan_index]["account"]["loan"]["events"][0]["corrects"] = json!("open-loan");
    for malformed in [missing_card, invalid_amount, duplicate, self_correction] {
        assert!(validate_import(&mut restored, malformed.clone()).is_err());
        assert!(save(&mut restored, malformed, "invalid-backup").is_err());
        assert_eq!(snapshot(&restored).unwrap(), empty);
    }
    validate_import(&mut restored, changes.clone()).unwrap();
    assert_eq!(snapshot(&restored).unwrap(), empty);
    save(&mut restored, changes.clone(), "restore-backup").unwrap();
    let result = snapshot(&restored).unwrap();
    assert_eq!(result["schedules"], snapshot(&source).unwrap()["schedules"]);
    for (id, field) in [
        ("mortgage", "loan"),
        ("card", "deposits"),
        ("card", "balance"),
    ] {
        assert_eq!(current(&restored, id)[field], current(&source, id)[field]);
    }
    for entry in backup["ledger"]["history"].as_array().unwrap() {
        assert!(
            result["history"].as_array().unwrap().contains(entry),
            "{entry}"
        );
    }
    let before = snapshot(&source).unwrap();
    assert!(validate_import(&mut source, changes.clone()).is_err());
    assert!(save(&mut source, changes, "invalid-restore").is_err());
    assert_eq!(snapshot(&source).unwrap(), before);
}

#[test]
fn replacement_and_corrected_month_survive_unlinking() {
    let mut db = open(Path::new(":memory:")).unwrap();
    let mut loan = account("car", "liability", "贷款", 1_710_000);
    let mut first = terms(1_710_000, 3, "2027-01-31");
    first["annual_rate_ppm"] = json!(210526);
    let mut opening = event("first", "open", "2027-01-01", Value::Null, first.clone());
    opening["replacement"] = json!("manual");
    opening["linked_from"] = json!("2027-01");
    loan["loan"] = json!({"kind":"车贷","terms":first,"linked":true,"linked_from":"2027-01",
        "card":null,"pending":false,"replacement":"manual","events":[opening]});
    let expense = json!({"id":"manual","revision":0,"name":"手工月供","amount":600000,"frequency":"monthly","year":2027,"start":1,"end":12,"deleted":false});
    save(&mut db, json!([{"expense":expense},change(loan)]), "new").unwrap();
    let charges = |db: &Connection| {
        loan::monthly(&accounts(db).unwrap(), 2027)
            .unwrap()
            .into_iter()
            .map(|r| (r.month, r.amount))
            .collect::<Vec<_>>()
    };
    assert_eq!(charges(&db), [(1, 600000), (2, 590000), (3, 580000)]);
    let mut second = first.clone();
    second["principal"] = json!(1140000);
    second["next_due"] = json!("2027-02-28");
    second["periods"] = json!(2);
    for (id, interest, corrects) in [
        ("payment", 30001, None),
        ("correction", 30000, Some("payment")),
    ] {
        let mut car = current(&db, "car");
        let mut row = event(
            id,
            "payment",
            "2027-01-31",
            car["loan"]["terms"].clone(),
            second.clone(),
        );
        row["principal"] = json!(570000);
        row["interest"] = json!(interest);
        row["debit"] = json!(570000 + interest);
        row["regular"] = json!(true);
        row["linked"] = json!(true);
        row["linked_from"] = json!("2027-01");
        row["corrects"] = json!(corrects);
        append(&mut car, row);
        save(&mut db, json!([change(car)]), id).unwrap();
    }
    assert_eq!(charges(&db), [(1, 600000), (2, 590000), (3, 580000)]);
    let mut car = current(&db, "car");
    append(
        &mut car,
        event("unlink", "edit", "2027-02-01", second.clone(), second),
    );
    car["loan"]["linked"] = json!(false);
    car["loan"]["replacement"] = Value::Null;
    car["loan"]["linked_from"] = json!("2027-02");
    save(&mut db, json!([change(car)]), "unlink").unwrap();
    assert_eq!(charges(&db), [(1, 600000)]);
    assert_eq!(
        snapshot(&db).unwrap()["loan_replacements"]["manual"],
        "2027-01"
    );
}
