//! Monthly loan projections. Monetary values use integer CNY cents.
//! No projection changes the verified balance or writes to storage.

mod profile;
pub(crate) use profile::{load, projections, store, validate_batch, SCHEMA};
pub use profile::{monthly, replacements, LoanEvent, Monthly, Profile};
mod schedule;
mod simulate;

use chrono::NaiveDate;
pub use schedule::schedule;
pub use simulate::simulate;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Annuity,
    EqualPrincipal,
    InterestOnly,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Reduce,
    Shorten,
    Settle,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RateChange {
    pub effective: NaiveDate,
    pub annual_rate_ppm: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Loan {
    pub principal: i64,
    pub periods: u32,
    /// 31_000 represents 3.10% per year.
    pub annual_rate_ppm: u32,
    pub method: Method,
    pub next_due: NaiveDate,
    /// The original day survives short months. Use 31 for month end.
    pub contract_day: u32,
    /// Agreed installment for annuity, principal portion for equal principal.
    pub regular_amount: Option<i64>,
    pub changes: Vec<RateChange>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Installment {
    pub number: u32,
    pub due: NaiveDate,
    pub annual_rate_ppm: u32,
    pub opening: i64,
    pub principal: i64,
    pub interest: i64,
    pub payment: i64,
    pub closing: i64,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub rows: Vec<Installment>,
    pub total_interest: i64,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    /// Zero means before the next installment.
    pub after_period: u32,
    pub amount: i64,
    pub fee: i64,
    pub strategy: Strategy,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Simulation {
    /// Both schedules start at the selected prepayment point.
    pub baseline: Schedule,
    pub revised: Schedule,
    pub updated: Option<Loan>,
    pub net_saving: i64,
    pub cash_required: i64,
}
