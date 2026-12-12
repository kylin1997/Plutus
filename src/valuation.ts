import type { Account, Deposit, Holding } from './types'

const maxCents = 999_999_999_999
const scale = 100_000_000n

function decimal(raw: string) {
  if (!/^\d{1,10}(\.\d{1,8})?$/.test(raw)) {
    throw new Error('请输入非负数，最多 10 位整数和 8 位小数')
  }
  const [whole, fraction = ''] = raw.split('.')
  return BigInt(whole) * scale + BigInt(fraction.padEnd(8, '0'))
}

function checkTotal(cents: number) {
  if (!Number.isSafeInteger(cents) || cents < 0 || cents > maxCents) {
    throw new Error('金额超出范围，请核对输入')
  }
  return cents
}

// Round each holding independently to the nearest cent, including half-cent ties.
function product(quantity: bigint, price: string) {
  const denominator = scale * scale
  const numerator = quantity * decimal(price) * 100n
  return checkTotal(Number((numerator + denominator / 2n) / denominator))
}

export function valueHolding(h: Holding) {
  const quantity = decimal(h.quantity)
  if (quantity <= 0n) throw new Error('持有数量须大于 0')
  const value = product(quantity, h.current_price)
  const cost = h.cost_price === null ? null : product(quantity, h.cost_price)
  const profit = cost === null ? null : value - cost
  const rate = cost ? (value - cost) / cost * 100 : null
  return { value, cost, profit, rate }
}

export function holdingTotals(holdings: Holding[]) {
  let value = 0
  let profit = 0
  let cost = 0
  let covered = 0
  for (const holding of holdings) {
    const result = valueHolding(holding)
    value += result.value
    if (result.cost !== null) {
      covered++
      cost += result.cost
      profit += result.value - result.cost
    }
  }
  return {
    value, covered, cost: covered ? cost : null, profit: covered ? profit : null,
    rate: cost ? profit / cost * 100 : null,
  }
}

export function portfolio(cash: number, holdings: Holding[]) {
  const totals = holdingTotals(holdings)
  return { ...totals, balance: checkTotal(cash + totals.value) }
}

export function termPrincipal(deposits: Deposit[]) {
  return deposits.reduce((sum, d) => sum + d.principal, 0)
}

export function estimatedInterest(deposit: Deposit) {
  if (deposit.estimated !== null) return deposit.estimated
  if (!deposit.rate) return null
  const days = (Date.parse(deposit.due) - Date.parse(deposit.start)) / 86400000
  const denominator = 36500n * scale
  const numerator = BigInt(deposit.principal) * decimal(deposit.rate) * BigInt(days)
  return Number((numerator + denominator / 2n) / denominator)
}

export function depositUpdate(account: Account, deposit: Deposit, transfer: boolean) {
  if (!deposit.name.trim()) throw new Error('请填写存款名称')
  if (!deposit.principal) throw new Error('本金须大于 0')
  if (!deposit.start || !deposit.due || deposit.start >= deposit.due) {
    throw new Error('到期日期须晚于存入日期')
  }
  if (deposit.rate) decimal(deposit.rate)
  const old = account.deposits.find(d => d.id === deposit.id)
  const demand = account.balance - termPrincipal(account.deposits)
  if (!old && transfer && deposit.principal > demand) throw new Error('转入本金超过活期余额')
  const balance = old ? account.balance - old.principal + deposit.principal :
    account.balance + (transfer ? 0 : deposit.principal)
  const deposits = [...account.deposits.filter(d => d.id !== deposit.id), deposit]
  return { ...account, deposits, balance: checkTotal(balance) }
}

export type Settlement = {
  id: string
  mode: 'withdraw' | 'principal' | 'compound'
  principal: number
  interest: number
  included: boolean
}

export function settle(account: Account, change: Settlement, nextDue: string, nextId: string) {
  const { id, mode, principal, interest, included } = change
  const term = account.deposits.find(d => d.id === id)
  if (!term) throw new Error('存单已变化，请重新核对')
  if (principal <= 0 || principal > term.principal) throw new Error('支取本金须大于 0 且不能超过存单本金')
  const deposits = account.deposits.filter(d => d.id !== id)
  const demand = account.balance - termPrincipal(account.deposits)
  if (mode === 'withdraw') {
    if (principal < term.principal) {
      deposits.push({ ...term, principal: term.principal - principal, estimated: null })
    }
  } else {
    if (principal !== term.principal || nextDue <= term.due) throw new Error('请选择新的到期日期')
    deposits.push({
      ...term, id: nextId, start: term.due, due: nextDue, estimated: null,
      principal: principal + (mode === 'compound' ? interest : 0),
    })
  }
  const paid = mode === 'compound' || included ? 0 : interest + (mode === 'withdraw' ? principal : 0)
  return { ...account, deposits, balance: checkTotal(demand + paid + termPrincipal(deposits)) }
}
