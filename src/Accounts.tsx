import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { FormEvent, TouchEvent } from 'react'
import {
  ArrowLeft, ArrowRight, ChartNoAxesColumn, CreditCard, House,
  Landmark, MoreHorizontal, Plus, RefreshCw, Search, Users, Wallet,
} from 'lucide-react'
import { amount, categories, parseMoney } from './types'
import type { Account, Category, PageProps, Save } from './types'
import { Button, Field, Modal } from './ui'
import Details from './Details'
import './accounts.css'

type Filter = Category | 'all'
type Action = 'new' | 'review' | null
type Props = PageProps & {
  filter: Filter
  onFilter: (filter: Filter) => void
  action: Action
  onAction: (action: Action) => void
  focusId?: string
  onLoan?: (id: string) => void
}
type Edit = { kind: 'create' | 'edit' | 'balance' | 'archive'; account: Account }
const order = Object.keys(categories) as Category[]
const icons = { liquid: Wallet, investment: ChartNoAxesColumn, fixed_asset: House, receivable: Users, liability: CreditCard }
const descriptions = {
  liquid: '记录储蓄卡、网络帐户和手头现金。储蓄卡可分别维护活期与定期。',
  investment: '按投资账户记录总额，也可以逐笔维护持仓和可用现金。',
  fixed_asset: '按房产或车辆的完整估值记录。贷款余额单独记入负债。',
  receivable: '记录借给他人的钱，以及尚未收到的款项。',
  liability: '记录目前仍需偿还的金额，使用正数填写。',
}

function emptyAccount(category: Category, subtype: string): Account {
  return {
    id: crypto.randomUUID(), category, subtype, name: '', institution: '', note: '',
    balance: 0, archived: false, checked_at: null, revision: 0,
    cash: null, holdings: [], deposits: [], mode: 'simple',
  }
}

function checkedAt(account: Account, compact = false) {
  if (!account.checked_at) return '尚未核对'
  const date = new Date(account.checked_at)
  return compact ? date.toLocaleDateString('zh-CN') + ' 核对' :
    '最近核对 ' + date.toLocaleString('zh-CN', { dateStyle: 'medium', timeStyle: 'short' })
}

function balanceLabel(account: Account) {
  if (account.subtype === '储蓄卡') return '活期余额'
  if (account.mode === 'detail') return '可用现金'
  return account.category === 'liability' ? '欠款余额' : '余额'
}

function AccountEditor({ edit, hidden, institutions, save, onClose, onSaved }: {
  edit: Edit; hidden: boolean; institutions: string[]; save: Save
  onClose: () => void; onSaved: (account: Account) => void
}) {
  const { account, kind } = edit
  const [subtype, setSubtype] = useState(account.subtype)
  const [detailed, setDetailed] = useState(account.mode === 'detail')
  const [value, setValue] = useState('')
  const [correct, setCorrect] = useState(false)
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const principal = account.deposits.reduce((sum, deposit) => sum + deposit.principal, 0)
  const previous = account.cash ?? account.balance - principal
  const label = balanceLabel({ ...account, subtype, mode: detailed ? 'detail' : 'simple' })
  const title = {
    create: '添加账户', balance: '更新' + label, edit: '编辑账户',
    archive: account.archived ? '恢复账户' : '归档账户',
  }[kind]
  let difference: number | null = null
  if (value.trim()) {
    try { difference = parseMoney(value) - previous } catch { difference = null }
  }

  const [discarding, setDiscarding] = useState(false)
  function requestClose() {
    if (saving) return
    if (dirty) setDiscarding(true)
    else onClose()
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (saving) return
    const form = new FormData(event.currentTarget)
    const next = { ...account }
    let reason: string = title
    try {
      if (kind === 'edit' || kind === 'create') {
        next.name = String(form.get('name')).trim()
        if (!next.name) throw new Error('请填写账户名称')
        next.institution = String(form.get('institution')).trim()
        next.note = String(form.get('note')).trim()
        if (kind === 'create') {
          next.subtype = subtype
          next.balance = parseMoney(value)
          next.mode = detailed ? 'detail' : 'simple'
          next.cash = detailed ? next.balance : null
          reason = '新建账户'
        }
      } else if (kind === 'balance') {
        const unchanged = (event.nativeEvent as SubmitEvent).submitter?.getAttribute('name') === 'check'
        const entered = unchanged ? previous : parseMoney(value)
        next.balance = account.balance - previous + entered
        if (account.mode === 'detail') next.cash = entered
        reason = entered === previous ? '核对余额' : correct ? '更正余额' : '更新余额'
      } else {
        next.archived = !account.archived
      }
      setError('')
      setSaving(true)
      await save([{ account: next, reason, checked: kind === 'balance' }])
      onSaved(next)
    } catch (cause) {
      setSaving(false)
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }

  return <Modal title={title} onClose={requestClose}>
    {discarding && <Modal title="放弃尚未保存的输入？" onClose={() => setDiscarding(false)}>
      <div className="actions">
        <Button variant="outline" onClick={() => setDiscarding(false)}>继续编辑</Button>
        <Button variant="destructive" onClick={onClose}>放弃修改</Button>
      </div>
    </Modal>}
    <form className="account-form" onSubmit={submit} onChange={() => setDirty(true)}>
      <div className="muted">{kind === 'create' ? categories[account.category][0] : account.name} · 人民币</div>
      {(kind === 'create' || kind === 'edit') && <>
        <div className="account-fields">
          <Field label="账户类型">
            <select value={subtype} disabled={kind === 'edit'} onChange={event => setSubtype(event.target.value)}>
              {categories[account.category].slice(1).map(name => <option key={name}>{name}</option>)}
            </select>
          </Field>
          <Field label="账户名称">
            <input name="name" defaultValue={account.name} autoFocus maxLength={60} required />
          </Field>
        </div>
        {kind === 'create' && account.category === 'investment' && <Field label="维护模式">
          <select value={detailed ? 'detail' : 'simple'} onChange={event => setDetailed(event.target.value === 'detail')}>
            <option value="simple">简易 · 账户总额</option>
            <option value="detail">明细 · 持仓与现金</option>
          </select>
        </Field>}
        <Field label="银行或机构（可选）">
          <input name="institution" list="account-institutions" defaultValue={account.institution}
            placeholder="同一家银行请使用相同名称" maxLength={80} />
        </Field>
        <datalist id="account-institutions">
          {institutions.map(name => <option key={name} value={name} />)}
        </datalist>
      </>}
      {kind === 'balance' && <div className="account-summary">
        <div>原{label}<strong>{amount(previous, hidden)} 元</strong></div>
        {subtype === '储蓄卡' && <div>定期本金<strong>{amount(principal, hidden)} 元</strong></div>}
        {detailed && <div>持仓市值<strong>{amount(account.balance - previous, hidden)} 元</strong></div>}
      </div>}
      {(kind === 'create' || kind === 'balance') && <>
        <Field label={(kind === 'create' ? '当前' : '新') + label + '（元）'}>
          <input className="account-amount-input" name="balance" value={value}
            autoFocus={kind === 'balance'} inputMode="decimal" autoComplete="off" placeholder="0.00"
            onChange={event => setValue(event.target.value)} required />
        </Field>
        {kind === 'create' && detailed && <small className="muted">只填现金金额，无现金填 0。保存后继续添加持仓。</small>}
        {kind === 'balance' && <>
          <div className="account-summary" aria-live="polite">
            <div>变化额<strong>{difference === null ? '—' :
              (difference > 0 && !hidden ? '+' : '') + amount(difference, hidden) + ' 元'}</strong></div>
            <div>账户新合计<strong>{difference === null ? '—' : amount(account.balance + difference, hidden) + ' 元'}</strong></div>
          </div>
          <label className="account-correct">
            <input type="checkbox" checked={correct} onChange={event => setCorrect(event.target.checked)} />
            更正录入错误，保留原记录
          </label>
        </>}
      </>}
      {(kind === 'create' || kind === 'edit') && <Field label="备注（可选）">
        <input name="note" defaultValue={account.note} maxLength={300} />
      </Field>}
      {kind === 'archive' && <p>{account.archived ? '恢复后，余额将重新计入总览。' : '归档后，余额将移出总览。历史记录会保留，日后可恢复。'}</p>}
      {error && <div className="account-error" role="alert">{error}</div>}
      <div className="account-submit">
        <Button type="submit" variant={kind === 'archive' && !account.archived ? 'destructive' : 'default'} disabled={saving}>
          {saving ? '保存中…' : kind === 'archive' ? title : kind === 'balance' ? '保存余额' :
            detailed && kind === 'create' ? '保存账户并添加持仓' : '保存账户'}
        </Button>
        {kind === 'balance' && <Button variant="outline" type="submit" name="check" formNoValidate
          disabled={saving || !!value.trim()}>确认余额未变</Button>}
      </div>
    </form>
  </Modal>
}

function AccountWizard({ accounts, initial, onChoose, onDone, onLoan }: {
  accounts: Account[]; initial: Filter; onChoose: (account: Account) => void; onDone: () => void; onLoan?: (id: string) => void
}) {
  const [step, setStep] = useState(initial === 'all' ? 0 : order.indexOf(initial))
  const [initialIds] = useState(() => new Set(accounts.map(account => account.id)))
  const added = accounts.filter(account => !initialIds.has(account.id))
  const category = order[step]
  const stepBar = useRef<HTMLDivElement>(null)
  const touch = useRef<{ x: number; y: number } | null>(null)
  useEffect(() => {
    stepBar.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [step])
  function swipe(event: TouchEvent) {
    if (!touch.current) return
    const { clientX, clientY } = event.changedTouches[0]
    const dx = clientX - touch.current.x
    if (Math.abs(dx) > 60 && Math.abs(clientY - touch.current.y) < 40) {
      setStep(Math.max(0, Math.min(order.length - 1, step + (dx < 0 ? 1 : -1))))
    }
    touch.current = null
  }
  return <section className="account-page">
    <div className="account-header">
      <Button variant="ghost" onClick={onDone}><ArrowLeft size={16}/> 返回</Button>
      <h1>添加账户</h1>
    </div>
    <div className="account-wizard">
      <div className="account-steps" ref={stepBar}>
        {order.map((key, pos) => <button key={key} aria-current={pos === step ? 'step' : undefined}
          onClick={() => setStep(pos)}>
          <strong>{categories[key][0]} <small>{pos + 1}/{order.length}</small></strong>
          <small>{accounts.filter(a => a.category === key && !a.archived).length} 个账户已记录</small>
        </button>)}
      </div>
      <div className="account-templates" onTouchStart={event => {
        touch.current = { x:event.touches[0].clientX, y:event.touches[0].clientY }
      }} onTouchEnd={swipe}>
        <p>{descriptions[category]}</p>
        {categories[category].slice(1).map(name => <button key={name} onClick={() => {
          if (name === '贷款' && onLoan) onLoan('')
          else onChoose(emptyAccount(category, name))
        }}>
          <span>{name === '贷款' && onLoan ? '添加贷款' : name}</span><Plus size={18}/>
        </button>)}
        {category === 'liability' && onLoan && <button onClick={() => onChoose(emptyAccount(category, '贷款'))}>
          <span>贷款（只记余额）</span><Plus size={18}/>
        </button>}
        {added.length > 0 && <p role="status">已保存 {added.length} 个账户 · {added.map(a => a.name).join('、')}</p>}
        <div className="actions">
          {step > 0 && <Button variant="ghost" onClick={() => setStep(step - 1)}>上一步</Button>}
          {step < order.length - 1 && <>
            <Button variant="outline" onClick={() => setStep(step+1)}>跳过此类</Button>
            <Button onClick={() => setStep(step+1)}>下一步 <ArrowRight size={15}/></Button>
          </>}
          <Button variant={step === order.length-1 ? 'default' : 'ghost'} onClick={onDone}>完成盘点</Button>
        </div>
      </div>
    </div>
  </section>
}

type ReviewState = '已核对' | '已跳过'
function Review({ ledger, hidden, save, onDone }: PageProps & {onDone: () => void}) {
  const [queue] = useState(() => ledger.accounts.filter(account => !account.archived && !account.loan)
    .sort((a,b) => (a.checked_at ?? '').localeCompare(b.checked_at ?? '')).map(a => a.id))
  const [states, setStates] = useState(new Map<string, ReviewState>())
  const [editing, setEditing] = useState<Account | null>(null)
  const [finished, setFinished] = useState(false)
  const controls = useRef(new Map<string, HTMLButtonElement>())
  const done = useRef<HTMLButtonElement>(null)
  const byId = new Map(ledger.accounts.filter(a => !a.archived).map(a => [a.id, a]))
  const ids = queue.filter(id => byId.has(id))
  const checked = [...states.values()].filter(status => status === '已核对').length
  const skipped = states.size - checked
  const pendingFocus = useRef<string | null | undefined>(undefined)
  useLayoutEffect(() => {
    if (editing || pendingFocus.current === undefined) return
    const next = pendingFocus.current ? controls.current.get(pendingFocus.current) : null
    pendingFocus.current = undefined
    const target = next ?? done.current
    target?.focus()
  }, [states, editing])

  function advance(id: string, status: ReviewState) {
    const remaining = ids.filter(next => id !== next && !states.has(next))
    pendingFocus.current = remaining.find(next => ids.indexOf(next) > ids.indexOf(id)) ?? remaining[0] ?? null
    setStates(new Map(states).set(id,status))
    setEditing(null)
  }
  return <section className="account-page">
    <div className="account-header">
      <h1>{finished ? '盘点结果' : '逐项盘点'}</h1>
      <Button ref={done} onClick={() => finished ? onDone() : setFinished(true)}>
        {finished ? '返回账户' : '结束盘点'}
      </Button>
    </div>
    <p className="muted" role="status">已核对 {checked} 项 · 已跳过 {skipped} 项 · 待核对 {ids.filter(id => !states.has(id)).length} 项</p>
    {!ids.length && <p>暂无可核对的账户。</p>}
    {ids.map(id => {
      const account = byId.get(id)!
      return <div className="account-review-row" key={id}>
        <button disabled={finished} ref={button => { if (button) controls.current.set(id,button); else controls.current.delete(id) }}
          onClick={() => setEditing(account)}>
          <span><strong>{account.name}</strong><small>{checkedAt(account)}</small></span>
          <strong className="num">{amount(account.balance, hidden)}</strong>
        </button>
        <small>{states.get(id) ?? '待核对'}</small>
        {!finished && !states.has(id) && <Button variant="ghost" onClick={() => advance(id,'已跳过')}>跳过</Button>}
      </div>
    })}
    {editing && <AccountEditor edit={{kind:'balance',account:editing}} hidden={hidden} save={save}
      institutions={[]} onClose={() => setEditing(null)} onSaved={account => advance(account.id,'已核对')}/>}
  </section>
}

function AccountRow({ account, hidden, selected, onSelect, onMenu, onUpdate }: {
  account: Account; hidden: boolean; selected: boolean
  onSelect: () => void; onMenu: () => void; onUpdate: () => void
}) {
  const Icon = icons[account.category]
  const touch = useRef<{x:number; y:number} | null>(null)
  const [revealed, setRevealed] = useState(false)
  function swipe(event: TouchEvent) {
    if (!touch.current) return
    const { clientX, clientY } = event.changedTouches[0]
    const dx = clientX - touch.current.x
    if (Math.abs(dx) > 45 && Math.abs(clientY-touch.current.y) < 32) setRevealed(dx < 0)
    touch.current = null
  }
  return <div className={'account-row' + (selected ? ' account-selected' : '')}
    data-category={account.category}
    onTouchStart={event => { touch.current = { x:event.touches[0].clientX, y:event.touches[0].clientY } }}
    onTouchEnd={swipe}
    onContextMenu={event => {event.preventDefault(); onMenu()}}>
    <button className="account-pick" onClick={onSelect} aria-pressed={selected}>
      <span className="account-icon"><Icon size={18}/></span>
      <span><strong>{account.name}</strong><small>{account.subtype}</small></span>
      <span className="account-row-amount"><strong className="num">{amount(account.balance,hidden)}</strong>
        <small>{account.archived ? '已归档' : checkedAt(account,true)}</small></span>
    </button>
    {revealed && !account.archived && <button className="account-quick" onClick={() => {
      setRevealed(false)
      onUpdate()
    }}>{account.loan ? '贷款详情' : '更新'}</button>}
    <button className="account-menu" aria-label={account.name + '更多操作'} onClick={onMenu}><MoreHorizontal size={18}/></button>
  </div>
}

function AccountGroup({ group, accounts, institution, hidden }: {
  group: string; accounts: Account[]; institution: boolean; hidden: boolean
}) {
  let assets=0, debts=0
  for (const account of accounts) {
    if (account.category === 'liability') debts += account.balance
    else assets += account.balance
  }
  return <div className="account-group" data-category={institution ? undefined : group}>
    <header>
      <strong>{institution ? group || '未填写机构' : categories[group as Category][0]} <small>{accounts.length}</small></strong>
      <strong className="num">{institution ? '净额 ' + amount(assets-debts,hidden) : amount(assets+debts,hidden)}</strong>
    </header>
    {institution && <div className="muted"><span>资产 {amount(assets,hidden)}</span><span>负债 {amount(debts,hidden)}</span></div>}
  </div>
}

function Inspector({ account, save, hidden, ledger, openEdit, onBack, autoAdd, onLoan }:
  PageProps & {account:Account; openEdit:(kind:Edit['kind'])=>void; onBack:()=>void; autoAdd:boolean; onLoan?: Props['onLoan']}) {
  const history = ledger.history.filter(item => item.account_id === account.id)
  const Icon = icons[account.category]
  return <section className="account-inspector" data-category={account.category}>
    <button className="account-back" onClick={onBack}><ArrowLeft size={16}/> 所有账户</button>
    <div className="account-category"><Icon size={16}/> {categories[account.category][0]}</div>
    <h2>{account.name}</h2>
    <strong className="account-total num">{amount(account.balance,hidden)}</strong>
    <div className="muted">人民币 · {checkedAt(account)}</div>
    {!account.loan && <div className="actions">
      {!account.archived && <>
        <Button onClick={() => openEdit('balance')}>更新{balanceLabel(account)}</Button>
        <Button variant="outline" onClick={() => openEdit('edit')}>编辑账户</Button>
      </>}
      <Button variant={account.archived ? 'default' : 'ghost'} onClick={() => openEdit('archive')}>
        {account.archived ? '恢复账户' : '归档'}
      </Button>
    </div>}
    {account.subtype === '贷款' && <Details account={account} save={save} hidden={hidden} onLoan={onLoan}/>}
    {!account.archived && (account.category === 'investment' || account.subtype === '储蓄卡') &&
      <Details account={account} save={save} hidden={hidden} autoAdd={autoAdd}/>}
    <dl className="account-data">
      <div><dt>类型</dt><dd>{account.subtype}</dd></div>
      <div><dt>银行或机构</dt><dd>{account.institution || '未填写'}</dd></div>
      <div><dt>备注</dt><dd>{account.note || '暂无备注'}</dd></div>
    </dl>
    <h3>余额记录</h3>
    {history.length === 0 && <p className="muted">暂无记录</p>}
    {history.map(entry => <div className="account-history" key={entry.id}>
      <span>{entry.reason}<small>{new Date(entry.at).toLocaleString('zh-CN')}</small></span>
      <span className="num">
        {entry.before !== null && entry.before !== entry.after && amount(entry.before,hidden)+' → '}
        {amount(entry.after,hidden)}
      </span>
    </div>)}
  </section>
}

export default function Accounts({ ledger, save, hidden, action, filter, onFilter, onAction, focusId, onLoan }: Props) {
  const [archived, setArchived] = useState(false)
  const [query, setQuery] = useState('')
  const [byInstitution, setByInstitution] = useState(false)
  const [selection, setSelection] = useState<string | null | undefined>(focusId)
  const [mobileDetail, setMobileDetail] = useState(!!focusId)
  const [edit, setEdit] = useState<Edit | null>(null)
  const [menu, setMenu] = useState<Account | null>(null)
  const [autoAdd, setAutoAdd] = useState<string>()
  const search = useRef<HTMLInputElement>(null)
  const matching = ledger.accounts.filter(account =>
    account.archived === archived &&
    (filter === 'all' || account.category === filter) &&
    [account.name, account.institution, account.subtype].some(field => field.toLowerCase().includes(query.trim().toLowerCase())))
  const groups = new Map<string, Account[]>()
  for (const account of matching) {
    const key = byInstitution ? account.institution : account.category
    if (!groups.has(key)) groups.set(key, [])
    groups.get(key)!.push(account)
  }
  const keys = byInstitution ? Array.from(groups.keys()) : order.filter(key => groups.has(key))
  const selected = selection === undefined ? groups.get(keys[0])?.[0] : matching.find(account => account.id === selection)
  const institutions = [...new Set(ledger.accounts.map(a => a.institution).filter(Boolean))]
  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f' && !document.querySelector('dialog[open]')) {
        event.preventDefault()
        setMobileDetail(false)
        requestAnimationFrame(() => search.current?.focus())
      }
    }
    if (!action) window.addEventListener('keydown', focusSearch)
    return () => window.removeEventListener('keydown', focusSearch)
  }, [action])

  function select(id: string) {
    setSelection(id)
    setMobileDetail(true)
    setAutoAdd(undefined)
  }

  function saved(account: Account) {
    setEdit(null)
    if (edit?.kind === 'archive') {
      setSelection(null)
      setMobileDetail(false)
    }
    if (edit?.kind === 'create') {
      setArchived(false)
      setQuery('')
      onFilter('all')
      select(account.id)
      if (account.mode === 'detail') {
        onAction(null)
        setAutoAdd(account.id)
      }
    }
  }

  function applyFilter(category: Filter, archive = false) {
    setArchived(archive)
    onFilter(category)
    if (selected && (archive !== selected.archived || (category !== 'all' && category !== selected.category))) {
      setSelection(null)
    }
  }

  if (action === 'review') return <Review ledger={ledger} save={save} hidden={hidden} onDone={() => onAction(null)} />
  return <>
    {action === 'new' ? <AccountWizard accounts={ledger.accounts} initial={filter}
      onChoose={account => setEdit({kind:'create',account})} onLoan={onLoan && (id => {onAction(null); onLoan(id)})} onDone={() => onAction(null)} /> :
      <section className={'account-page' + (mobileDetail && selected ? ' account-detail-open' : '')}>
        <div className="account-header">
          <h1>我的资产</h1>
          <div className="actions">
            <Button variant="outline" onClick={() => onAction('review')}><RefreshCw size={15}/> 盘点</Button>
            <Button onClick={() => onAction('new')}><Plus size={16}/> 添加账户</Button>
          </div>
        </div>
        <div className="account-columns">
          <section className="account-directory">
            <label className="account-search">
              <Search size={17}/>
              <input ref={search} type="search" placeholder="搜索账户或机构" aria-label="搜索账户或机构"
                value={query} onChange={event => setQuery(event.target.value)}/>
            </label>
            <div className="account-chips">
              <button aria-pressed={!archived && filter==='all'} onClick={() => applyFilter('all')}>全部</button>
              {order.map(category => <button key={category} aria-pressed={!archived && filter===category}
                onClick={() => applyFilter(category)}>{categories[category][0]}</button>)}
              <button aria-pressed={archived} onClick={() => applyFilter('all',true)}>已归档</button>
            </div>
            <div className="account-grouping">
              <button aria-pressed={byInstitution} onClick={() => setByInstitution(!byInstitution)}>
                <Landmark size={14}/> {byInstitution ? '按类别查看' : '按银行或机构汇总'}
              </button>
            </div>
            {keys.map(key => {
              const accounts = groups.get(key)!
              return <section key={key} className="account-set">
                <AccountGroup group={key} accounts={accounts} institution={byInstitution} hidden={hidden} />
                {accounts.map(account => <AccountRow key={account.id} account={account} hidden={hidden}
                  selected={account.id === selected?.id} onSelect={() => select(account.id)}
                  onMenu={() => setMenu(account)} onUpdate={() => {
                    if (account.loan) {
                      if (onLoan) onLoan(account.id)
                      else select(account.id)
                    } else setEdit({kind:'balance',account})
                  }}/>)}
              </section>
            })}
            {matching.length === 0 && <p className="account-empty">
              {query ? '未找到匹配的账户' : archived ? '暂无已归档账户' : '暂无账户，可从「添加账户」开始建账。'}
            </p>}
          </section>
          {selected ? <Inspector key={selected.id} account={selected} save={save} ledger={ledger} hidden={hidden}
            autoAdd={autoAdd===selected.id && selected.revision===1} onBack={() => setMobileDetail(false)}
            onLoan={onLoan} openEdit={kind => {if (!selected.loan) setEdit({kind,account:selected})}} /> : <div className="account-empty account-placeholder">
              {matching.length ? '选择一个账户查看明细' : '暂无账户明细'}
            </div>}
        </div>
      </section>}
    {menu && <Modal title={menu.name} onClose={() => setMenu(null)}>
      <div className="account-form">
        {menu.loan ? <Button disabled={!onLoan} onClick={() => {
          setMenu(null)
          onLoan?.(menu.id)
        }}>贷款详情</Button> : <>
          {!menu.archived && <>
            <Button onClick={() => {setEdit({kind:'balance', account:menu}); setMenu(null)}}>更新{balanceLabel(menu)}</Button>
            <Button variant="outline" onClick={() => {setEdit({kind:'edit',account:menu}); setMenu(null)}}>编辑账户</Button>
          </>}
          <Button variant="outline" onClick={() => {setEdit({kind:'archive',account:menu}); setMenu(null)}}>
            {menu.archived ? '恢复账户' : '归档账户'}
          </Button>
        </>}
      </div>
    </Modal>}
    {edit && !ledger.accounts.find(account => account.id === edit.account.id)?.loan && <AccountEditor edit={edit} institutions={institutions} hidden={hidden} save={save}
      onClose={() => setEdit(null)} onSaved={saved} />}
  </>
}
