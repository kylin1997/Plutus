use plutus_ledger::loan::{schedule, Loan, Method};
use std::io::{self, BufRead};

fn main() -> anyhow::Result<()> {
    let methods = [
        Method::Annuity,
        Method::EqualPrincipal,
        Method::InterestOnly,
    ];
    for line in io::stdin().lock().lines() {
        let line = line?;
        let fields: Vec<_> = line.split_whitespace().collect();
        anyhow::ensure!(
            fields.len() == 4,
            "expected principal, rate, periods, method"
        );
        let method: usize = fields[3].parse()?;
        anyhow::ensure!(method < methods.len(), "invalid method");
        let loan = Loan {
            principal: fields[0].parse()?,
            annual_rate_ppm: fields[1].parse()?,
            periods: fields[2].parse()?,
            method: methods[method],
            next_due: "2027-01-31".parse()?,
            contract_day: 31,
            regular_amount: None,
            changes: vec![],
        };
        let s = schedule(&loan)?;
        println!(
            "{} {} {} {}",
            s.rows[0].payment,
            s.total_interest,
            s.rows.len(),
            s.rows[s.rows.len() - 1].payment
        );
    }
    Ok(())
}
