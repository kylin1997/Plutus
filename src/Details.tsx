import { useState } from 'react'
import type { FormEvent, ReactNode } from 'react'
import { Button, Field, Modal } from './ui'
import { amount, categories, inputMoney, parseMoney } from './types'
import type { Account, Change, Deposit, Holding, Save } from './types'
import {
  depositUpdate, estimatedInterest, holdingTotals, portfolio, settle, termPrincipal, valueHolding,
} from './valuation'
import type { Settlement } from './valuation'
import './details.css'

type Props = { account: Account; save: Save; hidden: boolean; autoAdd?: boolean; onLoan?: (id: string) => void }
type EditProps = { account: Account; save: Save; close: () => void }
type Result<T> = { data: T; error?: never } | { data?: never; error: string }

function preview<T>(calculate: () => T): Result<T> {
  try {
    return { data: calculate() }
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) }
  }
}

function today() {
  return new Intl.DateTimeFormat('sv-SE', {timeZone: 'Asia/Shanghai'}).format(new Date())
}

function Money({ label, cents, hidden }: { label: string; cents: number | null; hidden?: boolean }) {
  return <span className="dt-money">
    <small>{label}</small>
    <strong className="num">{cents === null ? '—' : amount(cents, hidden)}</strong>
  </span>
}

function SavingsSummary({ account, hidden }: Pick<Props, 'account' | 'hidden'>) {
  const principal = termPrincipal(account.deposits)
  return <div className="dt-summary">
    <Money label="活期余额" cents={account.balance - principal} hidden={hidden}/>
    <Money label="定期本金" cents={principal} hidden={hidden}/>
    <Money label="卡内合计" cents={account.balance} hidden={hidden}/>
  </div>
}

function DetailForm({ children, submit, save, close, change, error }: {
  children: ReactNode; submit: string; save: Save; close: () => void; change?: Change; error?: string
}) {
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState('')
  async function apply(event: FormEvent) {
    event.preventDefault()
    if (!change || busy) return
    setBusy(true)
    try {
      await save([change])
      close()
    } catch (e) {
      setFailure(e instanceof Error ? e.message : String(e))
      setBusy(false)
    }
  }
  return <form className="dt-form" onSubmit={apply} onChange={() => setFailure('')}>
    {children}
    {(failure || error) && <p role="alert">{failure || error}</p>}
    <Button type="submit" disabled={!change || busy}>{busy ? '正在保存…' : submit}</Button>
  </form>
}

function DepositEditor({ account, save, close, original }: EditProps & { original?: Deposit }) {
  const [id] = useState(() => original?.id ?? crypto.randomUUID())
  const [transfer, setTransfer] = useState(true)
  const [name, setName] = useState(original?.name ?? '')
  const [principal, setPrincipal] = useState(original ? inputMoney(original.principal) : '')
  const [start, setStart] = useState(original?.start ?? today())
  const [due, setDue] = useState(original?.due ?? '')
  const [rate, setRate] = useState(original?.rate ?? '')
  const [estimate, setEstimate] = useState(original?.estimated == null ? '' : inputMoney(original.estimated))
  const [renew, setRenew] = useState(original?.renew ?? false)
  const [remind, setRemind] = useState(original?.remind ?? true)
  const result = preview(() => depositUpdate(account, {
    id, name: name.trim(), principal: parseMoney(principal), start, due, rate: rate.trim(),
    estimated: estimate.trim() ? parseMoney(estimate) : null, renew, remind,
  }, transfer))
  const reason = original ? '更正定期存款' : transfer ? '活期转定期' : '补录定期存款'
  return <Modal title={original ? '编辑定期' : '添加定期'} onClose={close}>
    <DetailForm submit="保存定期" save={save} close={close}
      change={result.data && { account: result.data, checked: false, reason }}
      error={principal && (due || !result.error?.includes('日期')) ? result.error : undefined}>
      {original ? <div className="muted">修改本金会调整卡内合计，活期余额单独核对。</div> :
        <Field label="本金来源">
          <select value={transfer ? 'transfer' : 'new'} onChange={e => setTransfer(e.target.value === 'transfer')}>
            <option value="transfer">从本卡活期转入</option>
            <option value="new">补录未计入余额的定期</option>
          </select>
        </Field>}
      <div className="dt-grid">
        <Field label="存款名称"><input maxLength={30} required value={name} onChange={e => setName(e.target.value)} /></Field>
        <Field label="本金（元）"><input required inputMode="decimal" value={principal} onChange={e => setPrincipal(e.target.value)} /></Field>
        <Field label="存入日期"><input type="date" required value={start} onChange={e => setStart(e.target.value)} /></Field>
        <Field label="到期日期"><input type="date" required value={due} onChange={e => setDue(e.target.value)} /></Field>
        <Field label="年利率（%）"><input inputMode="decimal" placeholder="可选" value={rate} onChange={e => setRate(e.target.value)} /></Field>
        <Field label="预计利息（元）"><input inputMode="decimal" placeholder="可选" value={estimate} onChange={e => setEstimate(e.target.value)} /></Field>
      </div>
      <label className="dt-check"><input type="checkbox" checked={renew} onChange={e => setRenew(e.target.checked)} />银行已设置自动转存</label>
      <label className="dt-check"><input type="checkbox" checked={remind} onChange={e => setRemind(e.target.checked)} />提前 7 天提醒</label>
      <SavingsSummary account={result.data ?? account} hidden={false}/>
    </DetailForm>
  </Modal>
}

function SettlementEditor({ account, save, close, deposit }: EditProps & { deposit: Deposit }) {
  const [mode, setMode] = useState<Settlement['mode']>('withdraw')
  const [principal, setPrincipal] = useState(inputMoney(deposit.principal))
  const [interest, setInterest] = useState('')
  const [included, setIncluded] = useState(false)
  const [nextDue, setNextDue] = useState('')
  const [nextId] = useState(() => crypto.randomUUID())
  const reasons = {withdraw:'定期支取', principal:'本金续存', compound:'本息续存'}
  const withdraw = mode === 'withdraw'
  const result = preview(() => {
    const settlement = {
      id: deposit.id, mode, principal: withdraw ? parseMoney(principal) : deposit.principal,
      interest: parseMoney(interest), included: mode !== 'compound' && included,
    }
    const next = settle(account, settlement, nextDue, nextId)
    return { account: next, reason: reasons[mode], checked: false, settlement }
  })
  return <Modal title="支取或续存" onClose={close}>
    <DetailForm submit={withdraw ? '确认支取' : '确认续存'} save={save} close={close}
      change={result.data} error={interest ? result.error : undefined}>
      <div>{deposit.name} · 本金 {amount(deposit.principal)} 元</div>
      <Field label="处理方式">
        <select value={mode} onChange={e => setMode(e.target.value as Settlement['mode'])}>
          <option value="withdraw">支取到活期</option>
          <option value="principal">本金续存，利息回活期</option>
          <option value="compound">本息续存</option>
        </select>
      </Field>
      {withdraw ?
        <Field label="本次支取本金（元）"><input required value={principal} inputMode="decimal" onChange={e => setPrincipal(e.target.value)} /></Field> :
        <Field label={`新的到期日期（从 ${deposit.due} 续存）`}><input required type="date" value={nextDue} onChange={e => setNextDue(e.target.value)} /></Field>}
      <Field label="实收利息（元）"><input required value={interest} inputMode="decimal" placeholder="无利息请填 0" onChange={e => setInterest(e.target.value)} /></Field>
      {mode !== 'compound' && <label className="dt-check"><input type="checkbox" checked={included} onChange={e => setIncluded(e.target.checked)} />账本活期已包含此次到账款</label>}
      {result.data && <><strong>处理后</strong><SavingsSummary account={result.data.account} hidden={false}/></>}
    </DetailForm>
  </Modal>
}

type DepositAction = { kind: 'edit'; deposit?: Deposit } | { kind: 'settle'; deposit: Deposit }

function Savings({ account, save, hidden }: Props) {
  const [action, setAction] = useState<DepositAction | null>(null)
  const close = () => setAction(null)
  const editable = !hidden && !account.archived
  const list = [...account.deposits].sort((a,b) => a.due.localeCompare(b.due))
  return <section className="dt-details">
    <SavingsSummary account={account} hidden={hidden}/>
    <div className="dt-row">
      <strong>定期存款 · {list.length} 笔</strong>
      {editable && <Button variant="outline" onClick={() => setAction({kind:'edit'})}>添加定期</Button>}
    </div>
    {list.map(d => {
      const estimate = estimatedInterest(d)
      const days = (Date.parse(d.due) - Date.parse(today())) / 86400000
      const reminder = d.remind && days <= 7
      return <article key={d.id} className="dt-item">
        <div className="dt-row"><strong>{d.name}</strong><b className="num">{amount(d.principal, hidden)} 元</b></div>
        <div className="muted">{d.start} 至 {d.due} {d.renew && ' · 自动转存'}</div>
        {reminder && <b className="dt-due">{days < 0 ? '已到期' : days === 0 ? '今日到期' : `${days} 天后到期`}</b>}
        <div className="muted">年利率 {hidden ? '••••' : d.rate ? d.rate + '%' : '—'} · 预计利息 {estimate === null ? '—' : amount(estimate, hidden) + ' 元'}</div>
        {editable && <div className="dt-actions">
          <Button variant="outline" onClick={() => setAction({kind:'edit',deposit:d})}>编辑定期</Button>
          <Button variant="outline" onClick={() => setAction({kind:'settle',deposit:d})}>支取或续存</Button>
        </div>}
      </article>
    })}
    {editable && action?.kind === 'edit' && <DepositEditor account={account} save={save} close={close} original={action.deposit}/>}
    {editable && action?.kind === 'settle' && <SettlementEditor account={account} save={save} close={close} deposit={action.deposit}/>}
  </section>
}

const units: Record<string, string> = {'贵金属':'克', '股票':'股', '基金':'份'}

function HoldingEditor({ holding, update, remove }: {
  holding: Holding; update: (item: Holding) => void; remove: () => void
}) {
  const unit = units[holding.subtype] ?? '单位'
  const quote = preview(() => valueHolding(holding))
  return <fieldset className="dt-item">
    <div className="dt-grid">
      <Field label="资产类型">
        <select value={holding.subtype} onChange={e => update({...holding, subtype: e.target.value})}>
          {categories.investment.slice(1).map(t => <option key={t}>{t}</option>)}
        </select>
      </Field>
      <Field label="代码（可选）"><input maxLength={20} value={holding.code} onChange={e => update({...holding, code:e.target.value})}/></Field>
      <Field label="持仓名称"><input maxLength={40} required value={holding.name} onChange={e => update({...holding, name:e.target.value})}/></Field>
      <Field label={`持有数量（${unit}）`}><input inputMode="decimal" required value={holding.quantity} onChange={e => update({...holding, quantity:e.target.value})}/></Field>
      <Field label={`成本价（元/${unit}）`}><input inputMode="decimal" placeholder="可留空" value={holding.cost_price ?? ''} onChange={e => update({...holding, cost_price:e.target.value || null})}/></Field>
      <Field label={`现价（元/${unit}）`}><input inputMode="decimal" required value={holding.current_price} onChange={e => update({...holding, current_price:e.target.value})}/></Field>
    </div>
    <div className="dt-row">
      <small>{quote.data ? `市值 ${amount(quote.data.value)} 元` : '填写数量与现价后估值'}</small>
      <Button type="button" variant="ghost" onClick={remove}>移除此持仓</Button>
    </div>
  </fieldset>
}

type Draft = { revision: number; cash: string; holdings: Holding[] }
const sessionDrafts = new Map<string, Draft>()

function newHolding(subtype: string): Holding {
  return { id: crypto.randomUUID(), subtype, code:'', name:'', quantity:'', cost_price:null, current_price:'' }
}

type PortfolioAction = { kind:'add' | 'all' | 'simple' } | { kind:'one'; id:string }

function PortfolioEditor({ account, save, close, action }: EditProps & {
  action: PortfolioAction
}) {
  const switching = account.mode === 'simple'
  const current = switching ? sessionDrafts.get(account.id) : undefined
  const [cash, setCash] = useState(current?.cash ?? (account.cash === null ? '' : inputMoney(account.cash)))
  const [holdings, setHoldings] = useState(() => {
    if (current) return current.holdings
    if (action.kind === 'add') return [newHolding(account.subtype)]
    if (action.kind === 'one') return account.holdings.filter(h => h.id === action.id)
    return account.holdings
  })
  const [confirmed, setConfirmed] = useState(false)
  const [checked, setChecked] = useState(false)
  const [correction, setCorrection] = useState(false)
  const [staleReviewed, setStaleReviewed] = useState(false)
  const stale = current && current.revision !== account.revision
  const result = preview(() => {
    let next = holdings.map(h => ({...h, name:h.name.trim(), code:h.code.trim()}))
    if (next.some(h => !h.name)) throw new Error('请填写持仓名称')
    if (action.kind === 'add') next = account.holdings.concat(next)
    if (action.kind === 'one') next = account.holdings.flatMap(h => h.id === action.id ? next : [h])
    const cashMinor = parseMoney(cash)
    const totals = portfolio(cashMinor, next)
    return { ...totals, next, cashMinor }
  })
  const totals = result.data
  const confirmDifference = switching && totals && totals.balance !== account.balance
  const permitted = (!confirmDifference || confirmed) && (!stale || staleReviewed)
  const reason = switching ? '切换至明细模式' : correction ? '更正持仓' : '更新持仓'
  const change: Change | undefined = totals && permitted ? {
    account: {...account, balance:totals.balance, mode:'detail', cash:totals.cashMinor, holdings:totals.next},
    checked: switching || checked, reason,
  } : undefined
  const title = switching ? '简易转明细' : action.kind === 'add' ? '添加持仓' : action.kind === 'one' ? '更新持仓' : '批量更新'
  const submit = switching ? '核对并切换' : '保存持仓'
  function editHoldings(items: Holding[]) {
    setHoldings(items)
    setConfirmed(false)
  }
  function saveDraft() {
    sessionDrafts.set(account.id, {holdings, cash, revision: current?.revision ?? account.revision})
    close()
  }
  return <Modal title={title} onClose={close}>
    <DetailForm submit={submit} change={change} close={close} save={async changes => {
      await save(changes)
      sessionDrafts.delete(account.id)
    }} error={cash && !holdings.some(h => !h.name || !h.quantity || !h.current_price) ? result.error : undefined}>
      {switching && <span className="muted">暂存草稿仅在本次运行中保留。确认切换后更新账户总额。</span>}
      <Field label="可用现金（元）">
        <input required inputMode="decimal" value={cash} onChange={e => {setCash(e.target.value); setConfirmed(false)}} />
      </Field>
      {holdings.map(h =>
        <HoldingEditor key={h.id} holding={h}
          update={updated => editHoldings(holdings.map(item => item.id === updated.id ? updated : item))}
          remove={() => editHoldings(holdings.filter(item => item.id !== h.id))}/>
      )}
      {action.kind !== 'one' && <Button variant="outline" type="button"
        onClick={() => editHoldings([...holdings, newHolding(account.subtype)])}>再添加一笔持仓</Button>}
      <div className="dt-summary" aria-live="polite">
        <Money label="原账户总额" cents={account.balance}/>
        <Money label="持仓市值" cents={totals?.value ?? null}/>
        <Money label="新账户总额" cents={totals?.balance ?? null}/>
      </div>
      {stale && <label className="dt-check"><input type="checkbox" checked={staleReviewed} onChange={e => setStaleReviewed(e.target.checked)}/>账户已更新，我已核对最新余额和草稿</label>}
      {confirmDifference && <label className="dt-check"><input type="checkbox" checked={confirmed} onChange={e => setConfirmed(e.target.checked)}/>确认采用新总额，差额 {amount(totals.balance - account.balance)} 元</label>}
      {switching && <Button type="button" variant="outline" onClick={saveDraft}>暂存草稿</Button>}
      {action.kind === 'all' && <label className="dt-check"><input type="checkbox" checked={checked} onChange={e => setChecked(e.target.checked)}/>已核对整户余额</label>}
      {!switching && action.kind !== 'add' && <label className="dt-check"><input type="checkbox" checked={correction} onChange={e => setCorrection(e.target.checked)}/>更正录入错误</label>}
    </DetailForm>
  </Modal>
}

function gainText(profit: number | null, rate: number | null, hidden: boolean) {
  if (hidden) return '••••'
  if (profit === null) return '—'
  const sign = profit > 0 ? '+' : ''
  return sign + amount(profit) + ' 元 · ' + (rate === null ? '—' : sign + rate.toFixed(2) + '%')
}

function Investment({ account, save, hidden, autoAdd }: Props) {
  const detail = account.mode === 'detail'
  const editable = !hidden && !account.archived
  const [action, setAction] = useState<PortfolioAction | null>(autoAdd && detail ? {kind:'add'} : null)
  const [hasDraft, setHasDraft] = useState(() => sessionDrafts.has(account.id))
  const totals = holdingTotals(account.holdings)
  function close() {
    setAction(null)
    setHasDraft(sessionDrafts.has(account.id))
  }
  return <section className="dt-details">
    {detail && <>
      <div className="dt-summary">
        <Money label="可用现金" cents={account.cash} hidden={hidden}/>
        <Money label="持仓市值" cents={totals.value} hidden={hidden}/>
      </div>
      <div className="dt-row">
        <span>持仓盈亏 <small className="muted">已填成本 {totals.covered}/{account.holdings.length} 笔</small></span>
        <strong className="num">{gainText(totals.profit, totals.rate, hidden)}</strong>
      </div>
      {account.holdings.map(h => {
        const quote = valueHolding(h)
        return <article key={h.id} className="dt-item">
          <div className="dt-row">
            <strong>{h.name} <small className="muted">{h.subtype} {h.code}</small></strong>
            {editable && <Button variant="ghost" aria-label={`编辑${h.name}`} onClick={() => setAction({kind:'one',id:h.id})}>编辑</Button>}
          </div>
          {!hidden && <div className="muted">{h.quantity} {units[h.subtype] ?? '单位'} · 成本价 {h.cost_price ?? '—'} · 现价 {h.current_price}</div>}
          <div className="dt-row"><Money label="持仓成本" cents={quote.cost} hidden={hidden}/><Money label="市值" cents={quote.value} hidden={hidden}/></div>
          <div className="dt-row"><span>持仓盈亏</span><b className="num">{gainText(quote.profit, quote.rate, hidden)}</b></div>
        </article>
      })}
    </>}
    {editable && <div className="dt-actions">
      {detail ? <>
        <Button variant="outline" onClick={() => setAction({kind:'add'})}>添加持仓</Button>
        {account.holdings.length > 0 && <Button variant="outline" onClick={() => setAction({kind:'all'})}>批量更新</Button>}
        <Button variant="ghost" onClick={() => setAction({kind:'simple'})}>切换至简易模式</Button>
      </> : <>
        <Button variant="outline" onClick={() => setAction({kind:'add'})}>{hasDraft ? '继续编辑草稿' : '切换至明细模式'}</Button>
        {hasDraft && <Button variant="ghost" onClick={() => {sessionDrafts.delete(account.id); setHasDraft(false)}}>放弃草稿</Button>}
      </>}
    </div>}
    {editable && action && (action.kind === 'simple' ?
      <Modal title="切换至简易模式" onClose={close}>
        <DetailForm save={save} close={close} submit="确认切换" change={{
          account: {...account, mode:'simple', holdings:[], cash:null},
          reason:'切换至简易模式', checked:false,
        }}>
          <p>当前总额 {amount(account.balance)} 元将作为账户余额保留。切换后直接更新总额，原持仓归入历史。</p>
        </DetailForm>
      </Modal> :
      <PortfolioEditor account={account} action={action} save={save} close={close}/>
    )}
  </section>
}

export default function Details(props: Props) {
  const key = props.account.id + ':' + props.account.revision
  if (props.account.subtype === '贷款') {
    const { account, hidden, onLoan } = props
    if (account.archived && !account.loan) return null
    return <div className="dt-actions">
      {onLoan && <Button disabled={hidden && !account.loan} onClick={() => onLoan(account.id)}>
        {account.loan ? '贷款详情' : '补充贷款条款'}
      </Button>}
      {!account.loan && <span className="muted">待补充贷款条款</span>}
    </div>
  }
  if (props.account.subtype === '储蓄卡') return <Savings key={key} {...props}/>
  if (props.account.category === 'investment') return <Investment key={key} {...props}/>
  return null
}
