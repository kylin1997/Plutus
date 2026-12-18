use anyhow::{ensure, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holding {
    pub id: String,
    pub name: String,
    pub code: String,
    pub subtype: String,
    pub quantity: String,
    pub cost_price: Option<String>,
    pub current_price: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deposit {
    pub id: String,
    pub name: String,
    pub principal: i64,
    pub start: String,
    pub due: String,
    pub rate: String,
    pub estimated: Option<i64>,
    pub renew: bool,
    pub remind: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan: Option<crate::loan::Profile>,
    pub id: String,
    pub revision: i64,
    pub category: String,
    pub subtype: String,
    pub name: String,
    pub institution: String,
    pub note: String,
    pub balance: i64,
    pub archived: bool,
    pub checked_at: Option<String>,
    pub mode: String,
    pub cash: Option<i64>,
    pub holdings: Vec<Holding>,
    pub deposits: Vec<Deposit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expense {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub amount: i64,
    pub frequency: String,
    pub year: i64,
    pub start: i64,
    pub end: i64,
    pub deleted: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settlement {
    pub id: String,
    pub principal: i64,
    pub interest: i64,
    pub included: bool,
    pub mode: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Change {
    Account {
        account: Box<Account>,
        reason: String,
        checked: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        settlement: Option<Settlement>,
        #[serde(skip_serializing)]
        history: Option<Vec<crate::transfer::HistoricalBalance>>,
    },
    Expense {
        expense: Expense,
    },
}

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

const MAX_AMOUNT: i64 = 999_999_999_999;

pub(crate) fn valid_amount(value: i64) -> bool {
    (0..=MAX_AMOUNT).contains(&value)
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 1024 && !name.contains('\0')
}

fn decimal(input: &str) -> Result<(i128, i128)> {
    let (whole, fraction) = input.split_once('.').unwrap_or((input, ""));
    ensure!(
        (1..=10).contains(&whole.len())
            && fraction.len() <= 8
            && !input.ends_with('.')
            && whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit()),
        "数量、利率和价格应为非负十进制数，最多八位小数"
    );
    let significand = format!("{whole}{fraction}").parse()?;
    Ok((significand, 10i128.pow(fraction.len() as u32)))
}

pub fn valuation(quantity: &str, price: &str) -> Result<i64, String> {
    let (q, qs) = decimal(quantity).map_err(|e| e.to_string())?;
    let (p, ps) = decimal(price).map_err(|e| e.to_string())?;
    let scale = qs * ps;
    let cents = (q * p * 100 + scale / 2) / scale;
    if cents > i128::from(MAX_AMOUNT) {
        return Err("持仓金额超出上限".into());
    }
    Ok(cents as i64)
}

fn valid_type(category: &str, subtype: &str) -> bool {
    matches!(
        (category, subtype),
        ("liquid", "储蓄卡" | "网络帐户" | "其它")
            | ("investment", "股票" | "基金" | "贵金属" | "其它投资")
            | ("fixed_asset", "房产" | "汽车" | "其它")
            | ("receivable", "应收款")
            | ("liability", "信用卡" | "贷款" | "应付款" | "其它")
    )
}

impl Expense {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            valid_id(&self.id) && valid_name(&self.name) && valid_amount(self.amount),
            "固定开支名称或金额无效"
        );
        ensure!(
            matches!(self.frequency.as_str(), "annual" | "monthly")
                && (1900..=9999).contains(&self.year)
                && (1..=12).contains(&self.start)
                && (self.start..=12).contains(&self.end),
            "固定开支生效时间无效"
        );
        Ok(())
    }
}

impl Account {
    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(profile) = &self.loan {
            profile.validate(self)?;
        }
        ensure!(
            valid_id(&self.id)
                && valid_name(&self.name)
                && valid_type(&self.category, &self.subtype),
            "账户名称或类别无效"
        );
        ensure!(
            valid_amount(self.balance)
                && self.institution.len() <= 1024
                && self.note.len() <= 16384,
            "金额超出范围或备注过长"
        );
        ensure!(
            self.deposits.len() <= 10000 && self.holdings.len() <= 10000,
            "账户明细过多"
        );
        ensure!(
            self.deposits.is_empty() || self.subtype == "储蓄卡",
            "定期仅能存于储蓄卡"
        );
        for d in &self.deposits {
            ensure!(
                valid_id(&d.id)
                    && valid_name(&d.name)
                    && d.principal > 0
                    && valid_amount(d.principal)
                    && d.estimated.is_none_or(valid_amount),
                "存单金额或名称无效"
            );
            ensure!(
                d.start.parse::<NaiveDate>()? < d.due.parse::<NaiveDate>()?,
                "到期日须晚于存入日"
            );
            if !d.rate.is_empty() {
                decimal(&d.rate)?;
            }
        }
        ensure!(self.demand() >= 0, "定期本金超过储蓄卡总额");
        if self.mode == "simple" {
            ensure!(
                self.cash.is_none() && self.holdings.is_empty(),
                "简易账户不可写入持仓或可用现金"
            );
            return Ok(());
        }
        ensure!(
            self.mode == "detail"
                && self.category == "investment"
                && self.cash.is_some_and(valid_amount),
            "投资模式或可用现金无效"
        );
        let mut total = self.cash.unwrap_or_default();
        for h in &self.holdings {
            ensure!(
                valid_id(&h.id)
                    && valid_name(&h.name)
                    && valid_type("investment", &h.subtype)
                    && decimal(&h.quantity)?.0 > 0,
                "持仓类型、名称或数量无效"
            );
            if let Some(cost) = &h.cost_price {
                valuation(&h.quantity, cost).map_err(anyhow::Error::msg)?;
            }
            total += valuation(&h.quantity, &h.current_price).map_err(anyhow::Error::msg)?;
        }
        ensure!(total == self.balance, "现金与持仓市值合计不等于账户余额");
        Ok(())
    }

    pub(crate) fn demand(&self) -> i64 {
        self.balance - self.deposits.iter().map(|d| d.principal).sum::<i64>()
    }
}

impl Settlement {
    pub(crate) fn validate(&self, old: &Account, next: &Account) -> Result<()> {
        let original = old
            .deposits
            .iter()
            .find(|d| d.id == self.id)
            .ok_or_else(|| anyhow::anyhow!("找不到未结清的存单"))?;
        ensure!(
            valid_amount(self.interest) && (1..=original.principal).contains(&self.principal),
            "支取本金或实收利息无效"
        );
        let remainder = original.principal - self.principal;
        let current = next.deposits.iter().find(|d| d.id == self.id);
        ensure!(
            current.map_or(0, |d| d.principal) == remainder,
            "支取后存单余额有误"
        );
        if let Some(d) = current {
            ensure!(
                d.start == original.start && d.due == original.due,
                "部分支取不能改变原存期"
            );
        }
        let (to_cash, renewal) = match self.mode.as_str() {
            "withdraw" => (self.principal + self.interest, 0),
            "principal" if remainder == 0 => (self.interest, self.principal),
            "compound" if remainder == 0 && !self.included => (0, self.principal + self.interest),
            _ => anyhow::bail!("续存方式无效"),
        };
        let added = if self.included { 0 } else { to_cash };
        ensure!(
            next.demand() == old.demand() + added
                && next.balance == old.balance - self.principal + renewal + added,
            "结算后活期或定期合计有误"
        );
        Ok(())
    }
}
