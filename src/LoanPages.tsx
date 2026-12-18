import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, Calculator, ChevronRight, Ellipsis, Plus, X } from 'lucide-react'
import { amount, parseMoney, type Account, type PageProps } from './types'
import { simulate, type Installment, type LoanEvent, type Profile, type Schedule, type Simulation, type Strategy } from './loans'
import LoanDrawer, { type LoanAction } from './LoanDrawer'
import { Button, Field } from './ui'
import './LoanPages.css'

type LoanProps = PageProps & {calculator:boolean;focus?:string}
type Drawer = {account:Account;action:LoanAction;event?:LoanEvent}
type View = 'list'|'detail'|'schedule'|'calculator'
const method = {Annuity:'等额本息',EqualPrincipal:'等额本金',InterestOnly:'先息后本'}
const eventLabel = {open:'建立贷款',edit:'编辑贷款',rate:'调整利率',payment:'核对还款',prepay:'提前还款',close:'结清',restore:'纠正误结清',card:'补核对银行卡'}
const kinds = ['房贷','车贷','消费贷','其他贷款']
const sum = (rows:Installment[], key:'payment'|'principal'|'interest') => rows.reduce((total,row)=>total+row[key],0)
const dateNow = () => new Date().toLocaleDateString('sv-SE')
const rate = (ppm:number) => (ppm/10000).toLocaleString('zh-CN',{maximumFractionDigits:4})+'%'
const blankLoan = ():Account => ({
  id:crypto.randomUUID(),revision:0,category:'liability',subtype:'贷款',name:'',institution:'',note:'',
  balance:0,archived:false,checked_at:null,mode:'simple',cash:null,holdings:[],deposits:[],
})

export default function Loans({ledger,save,hidden,calculator,focus}:LoanProps) {
  const accounts=ledger.accounts.filter(item=>item.category==='liability' && item.subtype==='贷款')
  const active=accounts.filter(item=>!item.archived)
  const eligible=active.filter(item=>item.loan && ledger.schedules[item.id]?.rows.length)
  const [view,setView]=useState<View>(calculator?'calculator':focus?'detail':'list')
  const [id,setId]=useState(focus ?? '')
  const [peek,setPeek]=useState('')
  const [drawer,setDrawer]=useState<Drawer|undefined>()
  const [filter,setFilter]=useState('')
  const [order,setOrder]=useState<{key:'name'|'balance'|'due'|'end';descending:boolean}>({key:'due',descending:false})
  const [menu,setMenu]=useState('')
  const [opening,setOpening]=useState('')
  const account=accounts.find(item=>item.id===id)
  const quick=accounts.find(item=>item.id===peek)
  const getRows=(item:Account)=>ledger.schedules[item.id]?.rows ?? []
  const money=(value:number)=>amount(value,hidden)
  const open=(account:Account,action:LoanAction,event?:LoanEvent)=>{
    setPeek('')
    setMenu('')
    setDrawer({account,action,event})
  }
  const go=(next:View,loanId=id)=>{setView(next);setId(loanId);setPeek('');setMenu('')}
  useEffect(()=>{
    setView(calculator?'calculator':focus?'detail':'list')
    setId(focus ?? '')
    setDrawer(focus==='' && !calculator?{account:blankLoan(),action:'open'}:undefined)
  },[calculator,focus])
  useEffect(()=>{
    if(opening && ledger.accounts.some(item=>item.id===opening)){
      setId(opening)
      setView('detail')
      setOpening('')
    }
  },[opening,ledger.accounts])
  useEffect(()=>{
    if(!peek && !menu)return
    const dismiss=(event:KeyboardEvent)=>{
      if(event.key==='Escape'){setPeek('');setMenu('')}
    }
    window.addEventListener('keydown',dismiss)
    return ()=>window.removeEventListener('keydown',dismiss)
  },[peek,menu])
  const selected=eligible.find(item=>item.id===id) ?? eligible[0]
  const actions=(item:Account,compact=false)=><div className="actions">
    {!compact && !item.archived && <Button variant="outline" onClick={()=>open(item,'edit')}>{item.loan?'编辑贷款':'补充贷款信息'}</Button>}
    {item.loan?.pending && <Button variant="outline" onClick={()=>open(item,'card')}>补核对银行卡</Button>}
    {item.loan && !item.archived && <>
      <Button variant="outline" onClick={()=>open(item,'rate')}>调整利率</Button>
      <Button variant="outline" onClick={()=>open(item,'payment')}>核对还款</Button>
      <Button variant="outline" onClick={()=>go('calculator',item.id)}><Calculator/>提前还款试算</Button>
      <Button onClick={()=>open(item,'prepay')}>提前还款</Button>
    </>}
    {item.archived && item.loan && <Button variant="outline" onClick={()=>open(item,'restore')}>纠正误结清</Button>}
  </div>
  const accountSummary=(item:Account)=>{
    const rows=getRows(item), next=rows[0], loan=item.loan?.terms
    return <><div className="loan-stats">
      <div><small>{item.archived?'结清后本金':'已核对剩余本金'}</small><strong>¥ {money(item.balance)}</strong></div>
      <div><small>当前执行年利率</small><strong>{loan?rate(loan.annual_rate_ppm):'—'}</strong></div>
      <div><small>剩余期数</small><strong>{loan?loan.periods+' 期':'—'}</strong></div>
      <div><small>预计结清日</small><strong>{rows.at(-1)?.due ?? '—'}</strong></div>
    </div>
    {next && <section className="loan-panel">
      <div className="spread"><h2>预计下期应还</h2><span className="muted">{next.due}</span></div>
      <strong className="loan-payment">¥ {money(next.payment)}</strong>
      <div className="loan-split" aria-hidden="true"><i style={{width:(next.payment?next.principal/next.payment*100:0)+'%'}}/></div>
      <div className="spread"><small>本金 ¥ {money(next.principal)}</small><small>利息 ¥ {money(next.interest)}</small></div>
      <div className="spread loan-bottom"><small>预计剩余利息 ¥ {money(sum(rows,'interest'))}</small><Button variant="ghost" onClick={()=>go('schedule',item.id)}>查看还款计划 <ChevronRight/></Button></div>
    </section>}
    {!loan && <p className="muted">补全贷款条款后可查看还款计划。</p>}</>
  }
  const table=(items:Account[], archived=false)=><div className="loan-table-wrap"><table className="loan-table">
    <thead><tr>{([['name','贷款'],['balance','剩余本金'],['due','下次还款日'],['end','预计结清日']] as const).map(([key,label])=><th key={key} aria-sort={order.key===key?(order.descending?'descending':'ascending'):'none'}><button onClick={()=>setOrder({key,descending:order.key===key && !order.descending})}>{label}{order.key===key && (order.descending?' ↓':' ↑')}</button></th>)}<th>操作</th></tr></thead>
    <tbody>{items.map(item=>{
      const rows=getRows(item)
      return <tr key={item.id} onClick={()=>setPeek(item.id)} onDoubleClick={()=>go('detail',item.id)} onContextMenu={event=>{event.preventDefault();setMenu(item.id)}}>
        <td><button className="loan-name" onClick={event=>{event.stopPropagation();setPeek(item.id)}}>{item.name}</button><small>{[item.institution,item.loan?.kind ?? '仅记录余额'].filter(Boolean).join(' · ')}</small>{item.loan?.pending && <span className="loan-pending">待核对银行卡</span>}</td>
        <td>{money(item.balance)}</td><td>{rows[0]?.due ?? '—'}</td><td>{rows.at(-1)?.due ?? '—'}</td>
        <td onClick={event=>event.stopPropagation()}><Button variant="ghost" aria-label={item.name+' 操作'} aria-expanded={menu===item.id} onClick={()=>setMenu(menu===item.id?'':item.id)}><Ellipsis/></Button></td>
      </tr>
    })}{items.length===0 && <tr><td colSpan={5} className="muted">{archived?'暂无已结清贷款':'暂无符合条件的贷款'}</td></tr>}</tbody>
  </table></div>
  const filtered=(items:Account[])=>items.filter(item=>!filter || item.loan?.kind===filter || (filter==='balance' && !item.loan)).sort((a,b)=>{
    const rowsA=getRows(a),rowsB=getRows(b)
    const value=order.key==='balance'?a.balance-b.balance:order.key==='name'?a.name.localeCompare(b.name,'zh-CN'):
      (order.key==='due'?rowsA[0]?.due ?? '9999':rowsA.at(-1)?.due ?? '9999').localeCompare(order.key==='due'?rowsB[0]?.due ?? '9999':rowsB.at(-1)?.due ?? '9999')
    return order.descending?-value:value
  })
  const today=dateNow(), month=today.slice(0,7)
  const allRows=active.flatMap(getRows)
  const monthly=allRows.filter(row=>row.due.startsWith(month))
  const overdue=allRows.filter(row=>row.due<month)
  const endDate=allRows.reduce((latest,row)=>row.due>latest?row.due:latest,'')
  const shownMenu=accounts.find(item=>item.id===menu)

  if(hidden)return <div className="loan-page">
    <h1>{calculator?'提前还款试算':'贷款管理'}</h1>
    <p className="muted">金额已隐藏。点击右上角的眼睛后可查看贷款明细和办理还款核对。</p>
    {active.map(item=><div key={item.id} className="list-row">{item.name}<strong>••••</strong></div>)}
  </div>
  return <div className="loan-page">
    {view==='calculator' ? <>
      {!calculator && <Button variant="ghost" onClick={()=>go(account?'detail':'list')}><ArrowLeft/>返回贷款</Button>}
      <h1>提前还款试算</h1>
      {selected ? <><Field label="选择贷款"><select value={selected.id} onChange={e=>setId(e.target.value)}>{eligible.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}</select></Field>
        <LoanCalculator key={selected.id} profile={selected.loan!} schedule={ledger.schedules[selected.id]} hidden={hidden}/></>
       : <p className="muted">暂无可试算的贷款。请先在贷款管理补全贷款条款。</p>}
    </> : view==='schedule' && account ? <>
      <Button variant="ghost" onClick={()=>go('detail')}><ArrowLeft/>返回贷款详情</Button>
      <div className="spread loan-heading"><h1>还款计划</h1><Button variant="outline" onClick={()=>go('calculator')}><Calculator/>提前还款试算</Button></div>
      <p className="muted">{account.name} · 金额单位 元</p><ScheduleTable key={account.id} rows={getRows(account)} hidden={hidden}/>
    </> : view==='detail' && account ? <>
      <Button variant="ghost" onClick={()=>go('list')}><ArrowLeft/>贷款管理</Button>
      <div className="spread loan-heading"><h1>{account.name}</h1>{actions(account)}</div>
      <p className="muted">{[account.institution,account.loan?.kind,account.loan && method[account.loan.terms.method],account.archived?'已结清':''].filter(Boolean).join(' · ')}</p>
      {accountSummary(account)}
      {account.loan && <>
        {account.loan.terms.changes.length>0 && <section className="loan-panel"><h2>计划利率调整</h2>{account.loan.terms.changes.map(change=><div className="spread loan-history" key={change.effective}><span>{change.effective} 生效</span><b>{rate(change.annual_rate_ppm)}</b></div>)}</section>}
        <section className="loan-panel"><h2>贷款变动</h2>
          {account.loan.events.map(event=><div className="loan-history spread" key={event.id}>
            <span>{event.date} · {event.corrects?'纠正 · ':''}{eventLabel[event.kind]}</span>
            {event.kind==='rate' && <small>{event.before && rate(event.before.annual_rate_ppm)} → {rate(event.after.changes.find(change=>!event.before?.changes.some(previous=>previous.effective===change.effective && previous.annual_rate_ppm===change.annual_rate_ppm))?.annual_rate_ppm ?? event.after.annual_rate_ppm)}</small>}
            {event.debit>0 && <small>本金 {money(event.principal)} · 利息 {money(event.interest)} · 费用 {money(event.fee)} · 扣款 {money(event.debit)}</small>}
            <b>剩余本金 ¥ {money(event.after.principal)}</b>
            {!account.archived && event===account.loan!.events.find(candidate=>candidate.kind!=='card') && (event.kind==='payment' || event.kind==='prepay') && <Button variant="ghost" onClick={()=>open(account,event.kind,event)}>纠正还款</Button>}
          </div>)}
        </section>
      </>}
    </> : <>
      <div className="spread loan-heading"><h1>贷款管理</h1><Button onClick={()=>open(blankLoan(),'open')}><Plus/>添加贷款</Button></div>
      <div className="loan-stats">
        <div><small>已核对剩余本金</small><strong>¥ {money(active.reduce((total,item)=>total+item.balance,0))}</strong></div>
        <div><small>本月待还 · {monthly.length} 期</small><strong>¥ {money(sum(monthly,'payment'))}</strong></div>
        <div><small>往期待核对 · {overdue.length} 期</small><strong>¥ {money(sum(overdue,'payment'))}</strong></div>
        <div><small>预计全部还清日</small><strong>{endDate || '—'}</strong></div>
      </div>
      <AnnualChart accounts={active} schedules={ledger.schedules} hidden={hidden}/>
      <section>
        <div className="spread loan-heading"><h2>贷款</h2><select aria-label="筛选贷款类型" value={filter} onChange={event=>setFilter(event.target.value)}><option value="">全部类型</option>{kinds.map(kind=><option key={kind}>{kind}</option>)}<option value="balance">仅记录余额</option></select></div>
        {table(filtered(active))}
      </section>
      {accounts.some(item=>item.archived) && <section className="loan-panel"><h2>已结清</h2>{table(filtered(accounts.filter(item=>item.archived)),true)}</section>}
    </>}
    {(quick || shownMenu) && <aside className="loan-quick" aria-label={quick?'贷款快速查看':'贷款操作'}>
      <div className="spread"><small>{quick?'贷款快速查看':'贷款操作'}</small><Button variant="ghost" aria-label="关闭" onClick={()=>{setPeek('');setMenu('')}}><X/></Button></div>
      {quick && <><h2>{quick.name}</h2><p className="muted">{quick.institution} · {quick.loan?.kind ?? '仅记录余额'}</p>{accountSummary(quick)}</>}
      <Button variant="outline" onClick={()=>go('detail',(quick ?? shownMenu)!.id)}>查看完整详情 <ChevronRight/></Button>
      {actions((quick ?? shownMenu)!)}
      {shownMenu?.loan && !shownMenu.archived && <Button variant="outline" onClick={()=>open(shownMenu,'close')}>结清贷款</Button>}
    </aside>}
    {drawer && <LoanDrawer account={drawer.account} action={drawer.action} event={drawer.event} ledger={ledger} save={save} hidden={hidden} onClose={()=>{
      if(drawer.action==='open')setOpening(drawer.account.id)
      setDrawer(undefined)
    }}/>}
  </div>
}

function AnnualChart({accounts,schedules,hidden}:{accounts:Account[];schedules:PageProps['ledger']['schedules'];hidden:boolean}) {
  const totals=new Map<string,number[]>()
  for(const account of accounts){
    const kind=Math.max(0,kinds.indexOf(account.loan?.kind ?? '其他贷款'))
    for(const row of schedules[account.id]?.rows ?? []){
      const year=row.due.slice(0,4), bucket=totals.get(year) ?? [0,0,0,0]
      bucket[kind]+=row.payment
      totals.set(year,bucket)
    }
  }
  const entries=[...totals].sort(([a],[b])=>a.localeCompare(b))
  const total=(bucket:number[])=>bucket.reduce((a,b)=>a+b,0)
  const max=Math.max(1,...entries.map(([,bucket])=>total(bucket)))
  const [focused,setFocused]=useState('')
  const year=entries.find(([key])=>key===focused) ?? entries[0]
  if(!year)return null
  return <section className="loan-panel">
    <div className="spread"><h2>年度还款计划</h2><small>{year[0]} 年待还 ¥ {amount(total(year[1]),hidden)}</small></div>
    <div className="loan-chart">{entries.map(([key,bucket])=><button type="button" className="loan-chart-year" key={key} aria-label={key+' 年待还 '+amount(total(bucket),hidden)} onFocus={()=>setFocused(key)} onMouseEnter={()=>setFocused(key)}>
      <span className="loan-stack">{bucket.map((money,index)=><i key={kinds[index]} className={'loan-kind-'+index} style={{height:(hidden?(money>0?20:0):money/max*100)+'%'}}/>)}</span>
      <small>{key}</small>
    </button>)}</div>
    <div className="actions loan-legend">{kinds.map((kind,index)=><small key={kind}><i className={'loan-kind-'+index}/>{kind}</small>)}</div>
  </section>
}

function ScheduleTable({rows,hidden}:{rows:Installment[];hidden:boolean}) {
  const years=[...new Set(rows.map(row=>row.due.slice(0,4)))]
  const [year,setYear]=useState('')
  const index=Math.max(0,years.indexOf(year))
  const selected=years[index]
  const annual=rows.filter(row=>row.due.startsWith(selected ?? '????'))
  const money=(value:number)=>amount(value,hidden)
  if(!rows.length)return <p className="muted">暂无剩余还款计划</p>
  return <section className="loan-panel">
    <div className="spread">
      <div className="actions"><Button variant="outline" disabled={!index} onClick={()=>setYear(years[index-1])}>上一年</Button><strong>{selected} 年</strong><Button variant="outline" disabled={index===years.length-1} onClick={()=>setYear(years[index+1])}>下一年</Button></div>
      <small>本年本金 ¥ {money(sum(annual,'principal'))} · 利息 ¥ {money(sum(annual,'interest'))} · 合计 ¥ {money(sum(annual,'payment'))}</small>
    </div>
    <div className="loan-table-wrap"><table className="loan-table"><thead><tr>{['期数','还款日期','年利率','本金','利息','应还合计','还款后本金'].map(title=><th key={title}>{title}</th>)}</tr></thead>
      <tbody>{annual.map(row=><tr key={row.due}><td>{row.number}</td><td>{row.due}</td><td>{rate(row.annual_rate_ppm)}</td><td>{money(row.principal)}</td><td>{money(row.interest)}</td><td>{money(row.payment)}</td><td>{money(row.closing)}</td></tr>)}</tbody>
    </table></div>
  </section>
}

function LoanCalculator({profile,schedule,hidden}:{profile:Profile;schedule:Schedule;hidden:boolean}) {
  const loan=profile.terms
  const [after,setAfter]=useState(0)
  const [fee,setFee]=useState('0')
  const [custom,setCustom]=useState('')
  const [strategy,setStrategy]=useState<Strategy>('Reduce')
  const [choices,setChoices]=useState(()=>[5000000,10000000,15000000,20000000].filter(value=>value<loan.principal))
  const [picked,setPicked]=useState<number[]>([])
  const [results,setResults]=useState<Record<number,Simulation|string>>({})
  const [expanded,setExpanded]=useState<number>()
  const [message,setMessage]=useState('')
  const [busy,setBusy]=useState(true)
  const current=Math.min(after,schedule.rows.length-1)
  const principal=current?schedule.rows[current-1].closing:loan.principal
  const values=[...new Set([...choices,principal])].sort((a,b)=>a-b)
  const valueKey=values.join(',')
  const baselineRows=schedule.rows.slice(current)
  const baselineInterest=sum(baselineRows,'interest')
  const money=(value:number)=>amount(value,hidden)
  const validStrategy=loan.method==='InterestOnly'?'Reduce':strategy
  const generation=useRef(0)
  useEffect(()=>{
    const token=++generation.current
    setResults({})
    let cost:number
    try{cost=parseMoney(fee || '0')}catch{setBusy(false);return}
    setBusy(true)
    const timer=setTimeout(()=>{
      void Promise.all(valueKey.split(',').map(Number).map(async value=>{
        if(value>principal)return [value,'超过试算日剩余本金'] as const
        try{return [value,await simulate(loan,{after_period:current,amount:value,fee:cost,strategy:value===principal?'Settle':validStrategy})] as const}
        catch(error){return [value,String(error)] as const}
      })).then(entries=>{
        if(generation.current===token){setResults(Object.fromEntries(entries));setBusy(false)}
      })
    },150)
    return ()=>{generation.current++;clearTimeout(timer)}
  },[current,fee,loan,principal,validStrategy,valueKey])
  const toggle=(value:number)=>setPicked(existing=>existing.includes(value)?existing.filter(item=>item!==value):[...existing.slice(-1),value])
  function add(){
    try{
      const customAmount=parseMoney(custom)
      if(!customAmount)throw new Error('请输入大于零的金额')
      if(customAmount!==principal)setChoices(items=>items.includes(customAmount)?items:[...items,customAmount])
      setPicked(items=>items.includes(customAmount)?items:[...items.slice(-1),customAmount])
      setCustom('')
      setMessage('')
    }catch(error){setMessage(error instanceof Error?error.message:String(error))}
  }
  const rowsFor=(value:number)=>value===0?baselineRows:typeof results[value]==='object'?results[value].revised.rows:undefined
  const netFor=(value:number)=>value===0?0:typeof results[value]==='object'?results[value].net_saving:undefined
  let feeError=''
  let displayedFee=0
  try{displayedFee=parseMoney(fee || '0')}catch(error){feeError=error instanceof Error?error.message:String(error)}
  const compared=[...picked].sort((a,b)=>a-b)
  const [low,high]=compared
  const lowNet=netFor(low),highNet=netFor(high),lowRows=rowsFor(low),highRows=rowsFor(high)
  const validComparison=lowNet!==undefined && highNet!==undefined && lowRows && highRows
  const adjacent=values.flatMap((high,index)=>{
    const low=values[index-1]
    const highNet=netFor(high),lowNet=netFor(low)
    return highNet===undefined || lowNet===undefined?[]:[{low,high,saving:highNet-lowNet}]
  })

  return <>
    <p className="muted">剩余本金 ¥ {money(loan.principal)} · 当前执行年利率 {rate(loan.annual_rate_ppm)} · {loan.periods} 期 · {method[loan.method]}</p>
    <section className="loan-panel">
      <h2>试算条件</h2>
      <p className="muted">按完整月计息，包含已知调息。结果仅供比较，不会更改贷款或银行卡余额。</p>
      <div className="loan-calc-inputs">
        <Field label="试算时点"><select value={current} onChange={event=>setAfter(Number(event.target.value))}><option value="0">当前余额 · 下期计息前</option>{schedule.rows.slice(0,-1).map((row,index)=><option value={index+1} key={row.due}>{row.due} 还款后</option>)}</select></Field>
        <Field label="每档手续费（元）"><input inputMode="decimal" value={fee} onChange={event=>setFee(event.target.value)}/></Field>
      </div>
      {feeError && <p role="alert">{feeError}</p>}
      <div className="actions loan-amounts">{[...choices].sort((a,b)=>a-b).map(value=><span className="loan-amount" key={value}>
        <Button variant={picked.includes(value)?'default':'ghost'} aria-pressed={picked.includes(value)} onClick={()=>toggle(value)}>¥ {money(value)}</Button>
        <Button variant="ghost" aria-label={'删除金额 '+money(value)} onClick={()=>{setChoices(items=>items.filter(item=>item!==value));setPicked(items=>items.filter(item=>item!==value))}}><X/></Button>
      </span>)}</div>
      <form className="actions loan-add" onSubmit={event=>{event.preventDefault();add()}}><input aria-label="自定义金额（元）" placeholder="自定义金额（元）" inputMode="decimal" value={custom} onChange={event=>setCustom(event.target.value)}/><Button variant="outline" type="submit"><Plus/>添加</Button></form>
      {message && <p role="alert">{message}</p>}
    </section>
    <div className="spread loan-heading">
      <h2>方案对比 <small>选择两档比较 · 金额单位 元</small></h2>
      <div className="actions"><Button variant={validStrategy==='Reduce'?'default':'outline'} aria-pressed={validStrategy==='Reduce'} onClick={()=>setStrategy('Reduce')}>减少月供</Button>{loan.method!=='InterestOnly' && <Button variant={validStrategy==='Shorten'?'default':'outline'} aria-pressed={validStrategy==='Shorten'} onClick={()=>setStrategy('Shorten')}>缩短期限</Button>}</div>
    </div>
    <div className="loan-table-wrap"><table className="loan-table">
      <thead><tr>{['提前还款','当期资金需求','下期应还','剩余期数','预计结清','剩余利息','节省利息','费用','扣费后净省','计划'].map(title=><th key={title}>{title}</th>)}</tr></thead>
      <tbody>{[0,...values].map(value=>{
        const isBaseline=value===0, result=results[value], rows=rowsFor(value)
        const calculated=typeof result==='object'?result:undefined
        const name=isBaseline?'维持现状':value===principal?'全部结清':money(value)
        return <tr key={value} className={picked.includes(value)?'loan-selected':''}>
          <td><label><input type="checkbox" checked={picked.includes(value)} onChange={()=>toggle(value)}/> {name}</label></td>
          {rows ? <>
            <td>{calculated?money(calculated.cash_required):'—'}</td>
            <td>{money(rows[0]?.payment ?? 0)}</td><td>{rows.length}</td>
            <td>{rows.at(-1)?.due ?? (current?schedule.rows[current-1]?.due:'当期')}</td>
            <td>{money(sum(rows,'interest'))}</td><td>{isBaseline?'—':money(baselineInterest-sum(rows,'interest'))}</td>
            <td>{calculated?money(displayedFee):'—'}</td><td className={calculated && calculated.net_saving<0?'loan-negative':''}>{calculated?money(calculated.net_saving):'—'}</td>
            <td><Button variant="ghost" onClick={()=>setExpanded(expanded===value?undefined:value)} aria-expanded={expanded===value}>明细</Button></td>
          </> : <td colSpan={9}>{typeof result==='string'?result:busy?'正在试算…':'请核对试算条件'}</td>}
        </tr>
      })}</tbody>
    </table></div>
    {validComparison && <p className="loan-comparison">多投入 ¥ {money(high-low)} · 额外净节省 ¥ {money(highNet-lowNet)} · 下期少还 ¥ {money((lowRows[0]?.payment ?? 0)-(highRows[0]?.payment ?? 0))} · 缩短 {lowRows.length-highRows.length} 期</p>}
    {adjacent.length>0 && <details className="loan-panel"><summary>相邻金额比较</summary>
      {adjacent.map(({low,high,saving})=><p key={high}>¥ {money(low)} → ¥ {money(high)} · 多投入 ¥ {money(high-low)} · 额外净节省 ¥ {money(saving)}</p>)}
    </details>}
    {expanded!==undefined && rowsFor(expanded) && <ScheduleTable key={expanded} rows={rowsFor(expanded)!} hidden={hidden}/>}
    <p className="muted">按完整月和已知调息估算。试算不会修改账本，实际还款以银行为准。</p>
  </>
}
