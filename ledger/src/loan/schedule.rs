use super::{Installment, Loan, Method, Schedule};
use anyhow::{ensure, Context, Result};
use chrono::{Datelike, NaiveDate};
use num_bigint::BigUint;

const MONTHLY_RATE_DENOMINATOR: u64 = 12_000_000;

/// Build the remaining contractual schedule from the loan's current checkpoint.
pub fn schedule(loan: &Loan) -> Result<Schedule> {
    let mut amount = regular_amount(loan)?;
    let mut rows = Vec::with_capacity(loan.periods as usize);
    let mut balance = loan.principal;
    let mut due = loan.next_due;
    let mut rate = loan.annual_rate_ppm;
    let mut changes = loan.changes.iter().peekable();
    let mut total_interest: i64 = 0;

    for idx in 0..loan.periods {
        let previous_rate = rate;
        while let Some(change) = changes.next_if(|c| c.effective <= due) {
            rate = change.annual_rate_ppm;
        }
        if rate != previous_rate && loan.method == Method::Annuity {
            amount = annuity_amount(balance, rate, loan.periods - idx)?;
        }
        let interest = interest(balance, rate)?;
        let principal = if idx + 1 == loan.periods {
            balance
        } else {
            match loan.method {
                Method::Annuity => {
                    ensure!(
                        amount >= interest,
                        "annuity payment does not cover interest"
                    );
                    (amount - interest).min(balance)
                }
                Method::EqualPrincipal => amount.min(balance),
                Method::InterestOnly => 0,
            }
        };
        let payment = principal
            .checked_add(interest)
            .context("payment overflow")?;
        let closing = balance - principal;
        total_interest = total_interest
            .checked_add(interest)
            .context("total interest overflow")?;
        rows.push(Installment {
            number: idx + 1,
            due,
            annual_rate_ppm: rate,
            opening: balance,
            principal,
            interest,
            payment,
            closing,
        });
        balance = closing;
        if balance == 0 {
            break;
        }
        due = next_month(due, loan.contract_day)?;
    }
    Ok(Schedule {
        rows,
        total_interest,
    })
}

/// Return the agreed regular amount, deriving an initial value when absent.
fn regular_amount(loan: &Loan) -> Result<i64> {
    validate_loan(loan)?;
    match loan.method {
        Method::InterestOnly => Ok(0),
        Method::Annuity => match loan.regular_amount {
            Some(amount) => Ok(amount),
            None => annuity_amount(loan.principal, loan.annual_rate_ppm, loan.periods),
        },
        Method::EqualPrincipal => match loan.regular_amount {
            Some(amount) => Ok(amount),
            None => round_ratio(loan.principal as u128, loan.periods as u128),
        },
    }
}

fn validate_loan(loan: &Loan) -> Result<()> {
    ensure!(
        loan.principal > 0 && crate::model::valid_amount(loan.principal),
        "principal must be positive"
    );
    ensure!(
        (1..=600).contains(&loan.periods),
        "periods must be between 1 and 600"
    );
    ensure!(
        (1..=31).contains(&loan.contract_day),
        "invalid contract day"
    );
    ensure!(
        loan.annual_rate_ppm <= 1_000_000,
        "annual rate exceeds limit"
    );
    ensure!(
        (1900..=9999).contains(&loan.next_due.year()),
        "date outside supported range"
    );
    let mut previous = None;
    for change in &loan.changes {
        ensure!(
            change.annual_rate_ppm <= 1_000_000,
            "annual rate exceeds limit"
        );
        ensure!(
            change.effective.year() <= 9999 && change.effective >= loan.next_due,
            "rate change precedes next due date"
        );
        if let Some(prev) = previous {
            ensure!(
                change.effective > prev,
                "rate changes must be strictly increasing"
            );
        }
        previous = Some(change.effective);
    }
    if loan.method == Method::InterestOnly {
        ensure!(
            loan.regular_amount.is_none(),
            "interest-only loans have no regular principal"
        );
    } else if let Some(amount) = loan.regular_amount {
        ensure!(
            amount > 0 && crate::model::valid_amount(amount),
            "invalid regular amount"
        );
        if loan.method == Method::Annuity
            && loan.periods > 1
            && loan
                .changes
                .first()
                .is_none_or(|c| c.effective > loan.next_due)
        {
            ensure!(
                amount > interest(loan.principal, loan.annual_rate_ppm)?,
                "regular payment must amortize principal"
            );
        }
    }
    Ok(())
}

fn interest(principal: i64, annual_rate_ppm: u32) -> Result<i64> {
    round_ratio(
        principal as u128 * u128::from(annual_rate_ppm),
        u128::from(MONTHLY_RATE_DENOMINATOR),
    )
}

fn annuity_amount(principal: i64, annual_rate_ppm: u32, periods: u32) -> Result<i64> {
    if annual_rate_ppm == 0 {
        return round_ratio(principal as u128, periods as u128);
    }
    let denom = BigUint::from(MONTHLY_RATE_DENOMINATOR);
    let rate = BigUint::from(annual_rate_ppm);
    let high = (&denom + &rate).pow(periods);
    let numerator = BigUint::from(principal as u64) * rate * &high;
    let divisor = &denom * (high - denom.pow(periods));
    let rounded = (numerator + (&divisor >> 1usize)) / divisor;
    i64::try_from(rounded).context("annuity amount overflow")
}

fn round_ratio(numerator: u128, denominator: u128) -> Result<i64> {
    i64::try_from((numerator + denominator / 2) / denominator).context("amount overflow")
}

fn next_month(date: NaiveDate, contract_day: u32) -> Result<NaiveDate> {
    let first = date
        .with_day(1)
        .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
        .filter(|d| d.year() <= 9999)
        .context("date outside supported range")?;
    let last = first
        .checked_add_months(chrono::Months::new(1))
        .and_then(|d| d.pred_opt())
        .context("date overflow")?;
    first
        .with_day(contract_day.min(last.day()))
        .context("invalid schedule date")
}
