use chrono::NaiveDate;
use plutus_ledger::loan::{schedule, simulate, Loan, Method, RateChange, Scenario, Strategy};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}
fn loan(method: Method) -> Loan {
    Loan {
        principal: 68_000_000,
        periods: 240,
        annual_rate_ppm: 31_000,
        method,
        next_due: date(2024, 1, 31),
        contract_day: 31,
        regular_amount: None,
        changes: vec![],
    }
}

#[test]
fn l02_annuity_schedule_and_shortening_prepayment() {
    let l = loan(Method::Annuity);
    let s = schedule(&l).unwrap();
    assert_eq!(
        (s.rows[0].payment, s.rows[0].interest, s.rows[0].closing),
        (380_539, 175_667, 67_795_128)
    );
    let r = simulate(
        &l,
        &Scenario {
            after_period: 0,
            amount: 10_000_000,
            fee: 0,
            strategy: Strategy::Shorten,
        },
    )
    .unwrap();
    assert_eq!(r.revised.rows.len(), 194);
    assert_eq!(
        (
            r.revised.rows[0].payment,
            r.revised.rows[0].interest,
            r.revised.rows[0].closing
        ),
        (380_539, 149_833, 57_769_294)
    );
    assert_eq!(
        (
            r.revised.rows.last().unwrap().payment,
            r.revised.total_interest
        ),
        (369_570, 15_813_597)
    );
}

#[test]
fn calendar_zero_rate_methods_and_schedule_invariants() {
    for method in [
        Method::Annuity,
        Method::EqualPrincipal,
        Method::InterestOnly,
    ] {
        let mut l = loan(method);
        l.principal = 100_000;
        l.periods = 3;
        l.annual_rate_ppm = 0;
        let s = schedule(&l).unwrap();
        assert_eq!(
            s.rows.iter().map(|r| r.due).collect::<Vec<_>>(),
            vec![date(2024, 1, 31), date(2024, 2, 29), date(2024, 3, 31)]
        );
        assert_eq!(s.rows.last().unwrap().closing, 0);
        for pair in s.rows.windows(2) {
            assert_eq!(pair[0].closing, pair[1].opening);
        }
        assert_eq!(s.total_interest, 0);
    }
}

fn early(strategy: Strategy, amount: i64) -> Scenario {
    Scenario {
        after_period: 0,
        amount,
        fee: 0,
        strategy,
    }
}

#[test]
fn l02_future_rate_change_keeps_shortened_term() {
    let mut l = loan(Method::Annuity);
    l.changes.push(RateChange {
        effective: date(2024, 2, 29),
        annual_rate_ppm: 28_500,
    });
    let r = simulate(&l, &early(Strategy::Shorten, 10_000_000)).unwrap();
    let rows = &r.revised.rows;
    assert_eq!(rows.len(), 194);
    assert_eq!(
        (rows[0].payment, rows[1].payment, rows[193].payment),
        (380539, 373496, 373379)
    );
    assert_eq!(r.revised.total_interest, 14_465_150);
    assert_eq!(schedule(&r.updated.unwrap()).unwrap(), r.revised);
}

#[test]
fn reduce_reprices_repayment_and_keeps_maturity() {
    let mut l = loan(Method::Annuity);
    l.regular_amount = Some(380539);
    let r = simulate(&l, &early(Strategy::Reduce, 10_000_000)).unwrap();
    assert_eq!(
        (r.revised.rows[0].payment, r.revised.rows.len()),
        (324578, 240)
    );
    let r = simulate(
        &loan(Method::InterestOnly),
        &early(Strategy::Reduce, 10_000_000),
    )
    .unwrap();
    assert_eq!(
        (r.revised.rows[0].payment, r.revised.rows[239].principal),
        (149833, 58000000)
    );
}

#[test]
fn reprice_then_prepay_twice_uses_active_terms() {
    let mut l = loan(Method::Annuity);
    l.changes = vec![
        RateChange {
            effective: date(2024, 2, 1),
            annual_rate_ppm: 28000,
        },
        RateChange {
            effective: date(2024, 3, 31),
            annual_rate_ppm: 32000,
        },
    ];
    let first = simulate(
        &l,
        &Scenario {
            after_period: 3,
            ..early(Strategy::Shorten, 10_000_000)
        },
    )
    .unwrap();
    let next = first.updated.unwrap();
    assert_eq!(next.annual_rate_ppm, 32000);
    assert_eq!(
        first.revised.rows[0].payment,
        first.baseline.rows[0].payment
    );
    assert_eq!(next.next_due, date(2024, 4, 30));
    let second = simulate(
        &next,
        &Scenario {
            after_period: 1,
            ..early(Strategy::Shorten, 5_000_000)
        },
    )
    .unwrap();
    assert_eq!(
        second.revised.rows[0].opening,
        first.revised.rows[0].closing - 5_000_000
    );
    assert_eq!(second.revised.rows[0].due, date(2024, 5, 31));
    assert!(second.revised.rows.len() < first.revised.rows.len() - 1);
}

#[test]
fn half_cent_rounds_up_and_february_preserves_contract_day() {
    let l = Loan {
        principal: 50,
        periods: 3,
        annual_rate_ppm: 120000,
        next_due: date(2027, 1, 31),
        ..loan(Method::InterestOnly)
    };
    let s = schedule(&l).unwrap();
    assert_eq!(s.total_interest, 3);
    assert_eq!(s.rows[1].due, date(2027, 2, 28));
    assert_eq!(s.rows[2].due, date(2027, 3, 31));
    assert_eq!(s.rows[2].payment, 51);
}

#[test]
fn fee_can_exceed_savings_and_full_payoff_ends_schedule() {
    let l = Loan {
        annual_rate_ppm: 0,
        periods: 3,
        principal: 30000,
        ..loan(Method::EqualPrincipal)
    };
    let r = simulate(
        &l,
        &Scenario {
            after_period: 1,
            fee: 250,
            ..early(Strategy::Settle, 20000)
        },
    )
    .unwrap();
    assert_eq!((r.net_saving, r.cash_required), (-250, 20250));
    assert!(r.revised.rows.is_empty() && r.updated.is_none());
}

#[test]
fn reject_invalid_contracts_and_prepayments() {
    let l = loan(Method::Annuity);
    for bad in [
        Loan {
            periods: 0,
            ..l.clone()
        },
        Loan {
            principal: -1,
            ..l.clone()
        },
        Loan {
            regular_amount: Some(1),
            ..l.clone()
        },
        Loan {
            contract_day: 0,
            ..l.clone()
        },
        Loan {
            next_due: date(9999, 12, 1),
            ..l.clone()
        },
    ] {
        assert!(schedule(&bad).is_err());
    }
    for bad in [
        early(Strategy::Reduce, 0),
        early(Strategy::Settle, 1),
        early(Strategy::Reduce, l.principal + 1),
        Scenario {
            fee: -1,
            ..early(Strategy::Reduce, 10)
        },
        Scenario {
            after_period: 240,
            ..early(Strategy::Reduce, 10)
        },
    ] {
        assert!(simulate(&l, &bad).is_err());
    }
    assert!(simulate(&loan(Method::InterestOnly), &early(Strategy::Shorten, 1234)).is_err());
}

#[test]
fn equal_principal_shortening_preserves_principal_not_payment() {
    let loan = Loan {
        principal: 120_000,
        periods: 12,
        annual_rate_ppm: 120_000,
        ..loan(Method::EqualPrincipal)
    };
    let shortened = simulate(&loan, &early(Strategy::Shorten, 30_000)).unwrap();
    let reduced = simulate(&loan, &early(Strategy::Reduce, 30_000)).unwrap();
    assert_eq!(shortened.revised.rows.len(), 9);
    assert_eq!(shortened.revised.rows[0].principal, 10_000);
    assert_eq!(shortened.revised.rows[0].payment, 10_900);
    assert_eq!(shortened.revised.total_interest, 4_500);
    assert_eq!(reduced.revised.rows.len(), 12);
    assert_eq!(reduced.revised.rows[0].principal, 7_500);
    assert_eq!(reduced.revised.total_interest, 5_850);
    assert_eq!(reduced.net_saving, 1_950);
}

#[test]
fn reject_duplicate_change_dates_and_overflowing_cash_requirement() {
    let mut loan = loan(Method::Annuity);
    let change = RateChange {
        effective: date(2024, 2, 29),
        annual_rate_ppm: 29_000,
    };
    loan.changes = vec![change.clone(), change];
    assert!(schedule(&loan).is_err());
    loan.changes.clear();
    assert!(simulate(
        &loan,
        &Scenario {
            fee: i64::MAX,
            ..early(Strategy::Reduce, 100)
        }
    )
    .is_err());
}
