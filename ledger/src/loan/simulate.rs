use super::{schedule, Loan, Method, Scenario, Schedule, Simulation, Strategy};
use anyhow::{ensure, Context, Result};

/// Compare only the remaining installments, excluding interest already paid.
/// The cash requirement assumes a period boundary and excludes intra-period accrual.
pub fn simulate(loan: &Loan, scenario: &Scenario) -> Result<Simulation> {
    ensure!(scenario.amount > 0, "prepayment amount must be positive");
    ensure!(scenario.fee >= 0, "fee must not be negative");
    ensure!(
        scenario.strategy != Strategy::Shorten || loan.method != Method::InterestOnly,
        "interest-only loans cannot shorten the term"
    );
    let mut baseline = schedule(loan)?;
    let past = scenario.after_period as usize;
    ensure!(
        past < baseline.rows.len(),
        "prepayment requires an outstanding installment"
    );
    baseline.rows.drain(..past);
    baseline.total_interest = baseline.rows.iter().map(|row| row.interest).sum();
    let next = &baseline.rows[0];
    ensure!(
        scenario.amount <= next.opening,
        "prepayment exceeds remaining principal"
    );
    ensure!(
        scenario.strategy != Strategy::Settle || scenario.amount == next.opening,
        "settlement must repay all remaining principal"
    );

    let cash_required = scenario
        .amount
        .checked_add(scenario.fee)
        .context("cash required overflow")?;
    let principal = next.opening - scenario.amount;
    let updated = if principal == 0 {
        None
    } else {
        let mut revised = Loan {
            principal,
            periods: baseline.rows.len() as u32,
            annual_rate_ppm: next.annual_rate_ppm,
            next_due: next.due,
            method: loan.method,
            contract_day: loan.contract_day,
            regular_amount: None,
            changes: Vec::new(),
        };
        if scenario.strategy == Strategy::Shorten {
            let fixed = if loan.method == Method::EqualPrincipal {
                next.principal
            } else {
                next.payment
            };
            ensure!(fixed > 0, "no positive regular payment for shortening");
            revised.regular_amount = Some(fixed);
            revised.periods = schedule(&revised)?.rows.len() as u32;
        }
        revised.changes.extend(
            loan.changes
                .iter()
                .filter(|c| c.effective > next.due)
                .cloned(),
        );
        Some(revised)
    };
    let revised = match &updated {
        Some(l) => schedule(l)?,
        None => Schedule {
            rows: Vec::new(),
            total_interest: 0,
        },
    };
    let net_saving = baseline
        .total_interest
        .checked_sub(revised.total_interest)
        .and_then(|n| n.checked_sub(scenario.fee))
        .context("net saving overflow")?;
    Ok(Simulation {
        baseline,
        revised,
        updated,
        net_saving,
        cash_required,
    })
}
