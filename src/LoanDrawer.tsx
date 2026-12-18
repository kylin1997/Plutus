import { useEffect, useState, type FormEvent } from 'react'
import { schedule, simulate, type Installment, type Loan, type LoanEvent, type Method, type Profile, type Strategy } from './loans'
import { amount, inputMoney, parseMoney, type Account, type Change, type Ledger, type Save } from './types'
import { Button, Field, Modal } from './ui'
import { termPrincipal } from './valuation'
import './loan-drawer.css'

export type LoanAction = 'open' | 'edit' | 'rate' | 'payment' | 'prepay' | 'close' | 'restore' | 'card'
interface Props {
  account: Account
  ledger: Ledger
  save: Save
  onClose: () => void
  action: LoanAction
  event?: LoanEvent
  hidden?: boolean
}
const titles: Record<LoanAction, string> = {
  open: '添加贷款', edit: '编辑贷款', rate: '调整利率', payment: '核对还款',
  prepay: '提前还款', close: '结清贷款', restore: '纠正误结清', card: '核对银行卡',
}
const methods: Record<Method, string> = { Annuity: '等额本息', EqualPrincipal: '等额本金', InterestOnly: '先息后本' }
const kinds = ['房贷', '车贷', '消费贷', '其他贷款']

function dateString(date: Date) {
  return [date.getFullYear(), String(date.getMonth() + 1).padStart(2, '0'), String(date.getDate()).padStart(2, '0')].join('-')
}
function nextMonth(due: string, anchor: number) {
  const [year, month] = due.split('-').map(Number)
  const end = new Date(year, month + 1, 0).getDate()
  return dateString(new Date(year, month, Math.min(anchor, end)))
}
function interestRate(raw: string) {
  if (!/^\d{1,3}(\.\d{1,4})?$/.test(raw)) throw new Error('请输入有效年利率，最多四位小数')
  const ppm = Math.round(Number(raw) * 10000)
  if (ppm > 1000000) throw new Error('年利率须在 0% 至 100% 之间')
  return ppm
}
function integer(raw: string, lowest: number, highest: number, name: string) {
  if (!/^\d+$/.test(raw) || Number(raw) < lowest || Number(raw) > highest) throw new Error(`${name}须在 ${lowest} 至 ${highest} 之间`)
  return Number(raw)
}
function redate(loan: Loan, due: string): Loan {
  const applied = loan.changes.filter(change => change.effective < due).at(-1)
  return { ...loan, next_due: due, annual_rate_ppm: applied?.annual_rate_ppm ?? loan.annual_rate_ppm,
    regular_amount: applied && loan.method === 'Annuity' ? null : loan.regular_amount,
    changes: loan.changes.filter(change => change.effective >= due) }
}
function regularProgress(loan: Loan, row: Installment): Loan {
  const next = nextMonth(row.due, loan.contract_day)
  return redate({
    ...loan, principal: row.closing, periods: row.closing ? loan.periods - 1 : 0,
    annual_rate_ppm: row.annual_rate_ppm,
    regular_amount: loan.method === 'InterestOnly' ? null : (loan.method === 'Annuity' ? row.payment : row.principal) || null,
    changes: loan.changes.filter(change => change.effective > row.due),
  }, next)
}
function latestSettlement(events: LoanEvent[]) {
  const operational = events.find(event => event.kind !== 'card')
  return operational?.before && !operational.after.principal ? operational : null
}

export default function LoanDrawer({ account, ledger, save, onClose, action, event, hidden }: Props) {
  const today = dateString(new Date())
  const profile = account.loan
  // A second correction must still use the original installment as its baseline.
  let original = event
  while (original?.corrects) {
    const target = original.corrects
    const preceding = profile?.events.find(item => item.id === target)
    if (!preceding) break
    original = preceding
  }
  const before = original?.before ?? profile?.terms ?? null
  const currentRow = !event ? ledger.schedules[account.id]?.rows[0] : undefined
  const [row, setRow] = useState(currentRow)
  const isEdit = action === 'open' || action === 'edit'
  const payment = action === 'payment'
  const early = action === 'prepay' || action === 'close'
  const repayment = payment || early
  const [balanceOnly, setBalanceOnly] = useState(false)
  const [name, setName] = useState(account.name)
  const [institution, setInstitution] = useState(account.institution)
  const [note, setNote] = useState(account.note)
  const [kind, setKind] = useState(profile?.kind ?? kinds[0])
  const [method, setMethod] = useState<Method>(before?.method ?? 'Annuity')
  const [rate, setRate] = useState(before ? String(before.annual_rate_ppm / 10000) : '')
  const [linked, setLinked] = useState(profile?.linked ?? true)
  const [linkedFrom, setLinkedFrom] = useState(profile?.linked_from || today.slice(0, 7))
  const [replacement, setReplacement] = useState(profile?.replacement ?? '')
  const [contractDay, setContractDay] = useState(before ? String(before.contract_day) : '')
  const [regularAmount, setRegularAmount] = useState(before?.regular_amount ? inputMoney(before.regular_amount) : '')
  const [date, setDate] = useState(event?.date ?? today)
  const [effective, setEffective] = useState(before?.next_due ?? today)
  const [strategy, setStrategy] = useState<Strategy>(action === 'close' ? 'Settle' : event?.strategy ?? 'Reduce')
  const [principalDraft, setPrincipal] = useState<string | null>(event ? inputMoney(event.principal) : null)
  const principal = principalDraft ?? (payment ? inputMoney(row?.principal ?? 0) : '')
  const [interestDraft, setInterest] = useState<string | null>(event ? inputMoney(event.interest) : null)
  const interest = interestDraft ?? (payment ? inputMoney(row?.interest ?? 0) : '0')
  const [fee, setFee] = useState(event ? inputMoney(event.fee) : '0')
  const [actualDraft, setActual] = useState<string | null>(event ? inputMoney(event.after.principal) : null)
  const [periodsDraft, setPeriods] = useState<string | null>(event ? String(event.after.periods) : null)
  const [dueDraft, setDue] = useState<string | null>(event ? event.after.next_due : null)
  const [debitDraft, setDebit] = useState<string | null>(event ? inputMoney(event.debit) : null)
  // Retain each card's opening revision for any saved balance.
  const [cards] = useState(() => ledger.accounts.filter(card => !card.archived && card.category === 'liquid' && card.subtype === '储蓄卡'))
  const [cardId, setCardId] = useState(event || (repayment && profile?.pending) ? '' : profile?.card ?? '')
  const card = cards.find(candidate => candidate.id === cardId)
  const [cardDraft, setCardDraft] = useState<string | null>(null)
  const [projected, setProjected] = useState<{ key: string; loan: Loan | null; error?: string }>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [openingPayment, setOpeningPayment] = useState<number>()
  const [confirmedZero, setConfirmedZero] = useState(false)
  const settled = early && strategy === 'Settle'
  const restore = profile ? latestSettlement(profile.events) : null
  const principalRaw = settled && before ? inputMoney(before.principal) : principal
  const previewKey = early && before ? `${principalRaw}/${strategy}` : ''
  const simulated = projected?.key === previewKey ? projected : undefined

  useEffect(() => {
    if (!payment || !before || currentRow) return
    let cancelled = false
    schedule(before).then(result => { if (!cancelled) setRow(result.rows[0]) })
      .catch(cause => { if (!cancelled) setError(String(cause)) })
    return () => { cancelled = true }
  }, [before, currentRow, payment])

  useEffect(() => {
    if (!early || !before || !principalRaw) return
    let cancelled = false
    async function project(terms: Loan) {
      try {
        const result = await simulate(terms, { after_period: 0, amount: parseMoney(principalRaw), fee: 0, strategy })
        if (!cancelled) setProjected({ key: previewKey, loan: result.updated })
      } catch (cause) {
        if (!cancelled) setProjected({ key: previewKey, loan: null, error: String(cause) })
      }
    }
    void project(before)
    return () => { cancelled = true }
  }, [early, before, principalRaw, strategy, previewKey])

  const progress = before && row && payment ? regularProgress(before, row) : null
  const projectedTerms = early ? simulated?.loan : progress
  const suggestedPrincipal = early && before ? (() => {
    try { return inputMoney(before.principal - parseMoney(principalRaw)) } catch { return '' }
  })() : projectedTerms ? inputMoney(projectedTerms.principal) : ''
  const actual = actualDraft ?? (isEdit ? (account.balance ? inputMoney(account.balance) : '') : suggestedPrincipal)
  const periods = periodsDraft ?? (isEdit ? before ? String(before.periods) : '' : projectedTerms ? String(projectedTerms.periods) : '')
  const due = dueDraft ?? (isEdit ? before?.next_due ?? '' : projectedTerms?.next_due ?? before?.next_due ?? '')
  const suggestedDebit = (() => {
    try { return early ? parseMoney(principalRaw) + parseMoney(interest) + parseMoney(fee) : row?.payment ?? 0 }
    catch { return 0 }
  })()
  const debit = debitDraft ?? inputMoney(suggestedDebit)
  const deposits = card ? termPrincipal(card.deposits) : 0
  const estimatedCardBalance = (() => {
    if (!card || event || !repayment) return null
    try { return card.balance - deposits - parseMoney(debit) } catch { return null }
  })()
  const cardBalance = cardDraft ?? (estimatedCardBalance !== null && estimatedCardBalance >= 0 ? inputMoney(estimatedCardBalance) : '')
  const overlapping = ledger.expenses.filter(expense =>
    !expense.deleted && expense.frequency === 'monthly' &&
    (expense.id === profile?.replacement || /房贷|车贷|月供|按揭|贷款/.test(expense.name))
  )
  const [overlapChoice, setOverlapChoice] = useState(profile?.linked ? profile.replacement ?? 'keep' : '')

  function editTerms(balance: number) {
    if (!due) throw new Error('请填写下次还款日')
    return redate({
      principal: balance, periods: integer(periods, 1, 600, '剩余期数'),
      annual_rate_ppm: interestRate(rate), method, next_due: due,
      contract_day: integer(contractDay || due.slice(-2), 1, 31, '合同还款日'),
      regular_amount: method !== 'InterestOnly' && regularAmount ? parseMoney(regularAmount) : null,
      changes: before?.changes ?? [],
    }, due)
  }
  useEffect(() => {
    if (!isEdit || balanceOnly) return
    let cancelled = false
    setOpeningPayment(undefined)
    const timer = window.setTimeout(() => {
      try {
        schedule(editTerms(parseMoney(actual))).then(result => {
          if (!cancelled) setOpeningPayment(result.rows[0]?.payment)
        }).catch(() => {})
      } catch { /* The form may still be incomplete. */ }
    }, 160)
    return () => { cancelled = true; window.clearTimeout(timer) }
  }, [isEdit, balanceOnly, actual, before, contractDay, due, method, periods, rate, regularAmount])

  async function submit(formEvent: FormEvent) {
    formEvent.preventDefault()
    if (busy) return
    setBusy(true)
    setError('')
    try {
      const reason = event ? '纠正还款结果' : titles[action]
      const changes: Change[] = []
      const nextAccount = { ...account }
      if (isEdit) {
        if (!name.trim()) throw new Error('请填写贷款名称')
        Object.assign(nextAccount, { name: name.trim(), institution: institution.trim(), note: note.trim(), balance: parseMoney(actual) })
      }
      if (isEdit && balanceOnly && !profile) {
        await save([{ account: nextAccount, checked: true, reason }])
        onClose()
        return
      }
      let terms: Loan
      let paidPrincipal = 0
      let paidInterest = 0
      let paidFee = 0
      let paidDebit = 0
      let cardActual: number | null = null
      let corrects = event?.id ?? null
      let pending = profile?.pending ?? false
      let linkedCard = isEdit ? card?.id ?? null : profile?.card ?? null
      if (isEdit) {
        if (linked && overlapping.length && !overlapChoice) throw new Error('请确认如何处理可能重叠的手工月供')
        if (linked && !/^\d{4}-(0[1-9]|1[0-2])$/.test(linkedFrom)) throw new Error('请填写有效的起始月份')
        terms = editTerms(nextAccount.balance)
      } else {
        if (!profile || !before) throw new Error('请先补充贷款资料')
        terms = before
        if (action === 'rate') {
          if (!effective || effective < before.next_due) throw new Error('新利率生效日须在下次还款日或之后')
          const newRate = interestRate(rate)
          terms = { ...before, changes: [
            ...before.changes.filter(change => change.effective !== effective),
            { effective, annual_rate_ppm: newRate },
          ].sort((a, b) => a.effective.localeCompare(b.effective)) }
        }
        if (repayment) {
          if (!date || date > today) throw new Error('请填写有效的实际还款日')
          if (payment && (!row || !progress)) throw new Error('无法加载本期还款计划')
          paidPrincipal = early ? parseMoney(principalRaw) : parseMoney(principal)
          paidInterest = parseMoney(interest)
          paidFee = early ? parseMoney(fee) : 0
          paidDebit = parseMoney(debit)
          if (early && paidDebit !== paidPrincipal + paidInterest + paidFee) throw new Error('本次扣款须等于还本、利息与手续费之和')
          let base = progress
          if (early) {
            const result = await simulate(before, { after_period: 0, amount: paidPrincipal, fee: paidFee, strategy })
            base = result.updated
          }
          const remaining = settled ? 0 : parseMoney(actual)
          if (remaining > before.principal) throw new Error('剩余本金不可超过还款前本金')
          if (payment && paidDebit < paidPrincipal) throw new Error('本次扣款不可少于还本金额')
          if (payment && paidDebit !== paidPrincipal + paidInterest) throw new Error('请按银行流水核对还本、利息和扣款合计')
          if (!remaining && !confirmedZero) throw new Error('请确认结清并停止未来月供')
          if (remaining && !due) throw new Error('请填写下次还款日')
          terms = redate({
            ...(base ?? before), principal: remaining,
            ...(base && (remaining !== base.principal || Number(periods) !== base.periods) ? { regular_amount: null } : {}),
            periods: remaining ? integer(periods, 1, 600, '剩余期数') : 0,
          }, due || before.next_due)
          pending = !card
          if (card) linkedCard = card.id
        }
        if (action === 'restore') {
          if (!account.archived || !restore?.before) throw new Error('当前贷款没有可恢复的结清记录')
          terms = restore.before
          corrects = restore.id
          pending = Boolean(profile.card || restore.card || profile.pending)
        }
        if (action === 'card') {
          if (!card) throw new Error('请选择银行卡')
          linkedCard = card.id
          pending = false
        }
      }
      if (event && profile?.events.find(item => item.kind !== 'card')?.id !== event.id) {
        throw new Error('贷款在这笔还款后已有其他变更，请核对最新结果')
      }
      if (terms.principal) {
        const plan = await schedule(terms)
        if (plan.rows.length !== terms.periods) throw new Error('当前月供会提前结清，请核对约定月供或剩余期数')
      }
      if (card && (repayment || action === 'card')) {
        cardActual = parseMoney(cardBalance)
        changes.push({ account: { ...card, balance: cardActual + deposits }, checked: true, reason })
      }
      const eventKind: LoanAction = isEdit && !profile ? 'open' : action
      const entry = {
        id: crypto.randomUUID(), kind: eventKind, date: repayment ? date : today,
        before: profile?.terms ?? null, after: terms,
        principal: paidPrincipal, interest: paidInterest, fee: paidFee, debit: paidDebit,
        strategy: early ? strategy : null, card: card?.id ?? null, card_balance: cardActual,
        corrects, regular: payment, linked,
        linked_from: linked ? linkedFrom : profile?.linked_from || linkedFrom,
        replacement: linked ? replacement || null : profile?.replacement ?? null,
      }
      const next: Profile = {
        kind, terms, linked, card: linkedCard, pending,
        events: [entry, ...(profile?.events ?? [])],
        replacement: linked ? replacement || null : profile?.replacement ?? null,
        linked_from: linked ? linkedFrom : profile?.linked_from || linkedFrom,
      }
      changes.unshift({ account: { ...nextAccount, loan: next, balance: terms.principal, archived: !terms.principal }, checked: true, reason })
      await save(changes)
      onClose()
    } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)) }
    finally { setBusy(false) }
  }

  const zeroBalance = repayment && (settled || /^0+(\.0{1,2})?$/.test(actual))
  const moneyField = (label: string, value: string, change: (value: string) => void, optional = false) =>
    <Field label={label}><input inputMode="decimal" required={!optional} value={value} onChange={e => change(e.target.value)}/></Field>
  const cardOptions = <select value={card?.id ?? ''} onChange={e => { setCardId(e.target.value); setCardDraft(null) }}>
    <option value="">{repayment ? '稍后核对' : '请选择'}</option>
    {cards.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
  </select>

  return <Modal title={event ? '纠正还款结果' : titles[action]} onClose={() => { if (!busy) onClose() }}>
    <form className={`loan-drawer${action === 'open' || repayment ? ' loan-drawer-side' : ''}`} onSubmit={submit}>
      {!isEdit && <div className="loan-drawer-summary"><strong>{account.name}{account.institution && " · "+account.institution}</strong><span>剩余本金 ¥ {amount(account.balance, hidden)}</span></div>}
      {isEdit && <>
        <div className="loan-drawer-grid">
          <Field label="贷款名称"><input required maxLength={80} value={name} onChange={e => setName(e.target.value)}/></Field>
          <Field label="贷款机构"><input maxLength={80} value={institution} onChange={e => setInstitution(e.target.value)}/></Field>
          {moneyField('剩余本金（元）', actual, setActual)}
          <Field label="备注"><input value={note} onChange={e => setNote(e.target.value)}/></Field>
        </div>
        {!profile && <label className="loan-drawer-check"><input type="checkbox" checked={balanceOnly} onChange={e => setBalanceOnly(e.target.checked)}/>只记录余额</label>}
        {!balanceOnly && <>
          <h3>贷款条款</h3>
          <div className="loan-drawer-grid">
            <Field label="贷款类型"><select value={kind} onChange={e => setKind(e.target.value)}>{kinds.map(item => <option key={item}>{item}</option>)}</select></Field>
            <Field label="还款方式"><select value={method} onChange={e => { setMethod(e.target.value as Method); setRegularAmount('') }}>
              {Object.entries(methods).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
            </select></Field>
            {moneyField('执行年利率（%）', rate, setRate)}
            <Field label="剩余期数（月）"><input inputMode="numeric" required value={periods} onChange={e => setPeriods(e.target.value)}/></Field>
            <Field label="下次还款日"><input type="date" required value={due} onChange={e => setDue(e.target.value)}/></Field>
            <Field label="合同还款日（1–31）"><input inputMode="numeric" placeholder={due ? due.slice(-2) : undefined} value={contractDay} onChange={e => setContractDay(e.target.value)}/></Field>
            {method !== 'InterestOnly' && moneyField(method === 'Annuity' ? '约定月供（元，选填）' : '约定每期本金（元，选填）', regularAmount, setRegularAmount, true)}
            <Field label="还款银行卡">{cardOptions}</Field>
          </div>
          <label className="loan-drawer-check"><input type="checkbox" checked={linked} onChange={e => setLinked(e.target.checked)}/>计入固定开支</label>
          {linked && <div className="loan-drawer-grid">
            <Field label="生效月份"><input type="month" required value={linkedFrom} onChange={e => setLinkedFrom(e.target.value)}/></Field>
            <Field label="手工月供项目"><select required={Boolean(overlapping.length)} value={overlapChoice} onChange={e => {
              setOverlapChoice(e.target.value); setReplacement(e.target.value === 'keep' ? '' : e.target.value)
            }}>
              <option value="">请选择</option><option value="keep">保留手工项目</option>
              {ledger.expenses.filter(item => !item.deleted && item.frequency === 'monthly').map(item =>
                <option value={item.id} key={item.id}>替换 {item.name} · {item.year} 年</option>)}
            </select></Field>
          </div>}
          {openingPayment !== undefined && <p className="loan-drawer-hint">预计下期应还 ¥ {amount(openingPayment, hidden)}</p>}
          {linked && overlapping.length > 0 && <p className="loan-drawer-hint">账本有可能重叠的手工月供。请选择是否从生效月份起替换。</p>}
        </>}
      </>}
      {action === 'rate' && <div className="loan-drawer-grid">
        {moneyField('新年利率（%）', rate, setRate)}
        <Field label="生效日期"><input type="date" required value={effective} min={before?.next_due} onChange={e => setEffective(e.target.value)}/></Field>
      </div>}
      {repayment && <>
        {row && payment && <p className="loan-drawer-hint">{row.due} 应还 ¥ {amount(row.payment, hidden)} · 本金 ¥ {amount(row.principal, hidden)} · 利息 ¥ {amount(row.interest, hidden)}</p>}
        <div className="loan-drawer-grid">
          {early && action !== 'close' && <Field label="提前还款方式"><select value={strategy} onChange={e => setStrategy(e.target.value as Strategy)}>
            <option value="Reduce">减少月供</option>
            {before?.method !== 'InterestOnly' && (before?.periods ?? 0) > 1 && <option value="Shorten">缩短期限</option>}
            <option value="Settle">全部结清</option>
          </select></Field>}
          <Field label="实际还款日"><input type="date" required max={today} value={date} onChange={e => setDate(e.target.value)}/></Field>
          {early && <>
            {settled ? <Field label="提前还本（元）"><input readOnly value={principalRaw}/></Field> : moneyField('提前还本（元）', principalRaw, setPrincipal)}
            {moneyField('利息（元）', interest, setInterest)}
            {moneyField('手续费（元）', fee, setFee)}
          </>}
        </div>
        {simulated?.error && <p className="form-error" role="alert">{simulated.error}</p>}
        <h3>银行还款结果</h3>
        <div className="loan-drawer-grid">
          {!settled && moneyField('剩余本金（元）', actual, setActual)}
          {!zeroBalance && <>
            <Field label="剩余期数（月）"><input inputMode="numeric" required value={periods} onChange={e => setPeriods(e.target.value)}/></Field>
            <Field label="下次还款日"><input type="date" required value={due} onChange={e => setDue(e.target.value)}/></Field>
          </>}
          {payment && <>
            {moneyField('还本（元）', principal, setPrincipal)}
            {moneyField('利息（元）', interest, setInterest)}
          </>}
          {moneyField('本次扣款合计（元）', debit, setDebit)}
        </div>
        {zeroBalance && <label className="loan-drawer-check"><input type="checkbox" required checked={confirmedZero} onChange={e => setConfirmedZero(e.target.checked)}/>确认结清并停止未来月供</label>}
        {actualDraft !== null && suggestedPrincipal && actual !== suggestedPrincipal && !settled &&
          <p className="loan-drawer-hint">推算剩余本金 ¥ {amount(Number(suggestedPrincipal) * 100, hidden)}。将保存你填写的银行结果。</p>}
      </>}
      {(repayment || action === 'card') && <>
        <h3>银行卡余额</h3>
        {!card && repayment && <p className="loan-drawer-hint">稍后核对只更新贷款，核对银行卡前净资产可能偏高。</p>}
        {event && <p className="loan-drawer-hint">纠正还款时请填写银行当前活期余额。</p>}
        {action === 'card' && <p className="loan-drawer-hint">请填写银行当前活期余额，定期本金会另行计入卡余额。</p>}
        <div className="loan-drawer-grid">
          <Field label="还款账户">{cardOptions}</Field>
          {card && moneyField(repayment && !event ? '扣款后活期余额（元）' : '当前活期余额（元）', cardBalance, setCardDraft)}
        </div>
        {estimatedCardBalance !== null && estimatedCardBalance < 0 && <p className="loan-drawer-hint">预计活期余额为负，请填写实际余额或稍后核对。</p>}
      </>}
      {action === 'restore' && (restore?.before ?
        <p>恢复本金 ¥ {amount(restore.before.principal, hidden)}、剩余 {restore.before.periods} 期及原还款计划，保留结清和纠正记录。还款卡请另行核对。</p> :
        <p role="alert">当前贷款没有可恢复的结清记录。</p>)}
      {error && <p className="form-error" role="alert">{error}</p>}
      <footer className="loan-drawer-actions">
        <Button variant="outline" disabled={busy} onClick={onClose}>取消</Button>
        <Button type="submit" disabled={busy || (action === 'restore' && !restore)}>{busy ? '正在保存…' : action === 'restore' ? '确认恢复' : '保存'}</Button>
      </footer>
    </form>
  </Modal>
}
