import { useState } from 'react'
import { ChevronRight, Plus, RefreshCw } from 'lucide-react'
import { amount, categories, type Account, type Category, type PageProps } from './types'
import { Button } from './ui'
import { ExpenseSummary, loanMonths, loanReplacementCutoffs } from './Expenses'
import { holdingTotals, valueHolding } from './valuation'

export type OpenAccounts=(filter?:Category|'all', action?:'new'|'review'|null, focus?:string)=>void
const palette=['#48808f','#8066a4','#b56b43','#6480ac','#8e604c','#c38159','#748176','#caa57a']
const percent=(n:number,base:number,hidden:boolean)=>hidden?'••••':base?(n*100/base).toFixed(2).replace(/0$/,'')+'%':'—'
type Slice={name:string;value:number}
function breakdown(accounts:Account[],by:(a:Account)=>string){
  const groups=new Map<string,number>()
  for(const a of accounts)groups.set(by(a),(groups.get(by(a))??0)+a.balance)
  return [...groups].map(([name,value])=>({name,value}))
}
function Panel({rows,title,total,hidden,debt,assets,open}:{rows:Slice[];title:string;total:number;hidden:boolean;debt:boolean;assets:number;open:OpenAccounts}){
  const color=(i:number)=>palette[i+(debt?4:0)]
  return <section className="card composition">
    <div className="spread"><h2>{title}</h2><Button variant="ghost" onClick={()=>open(debt?'liability':'all')}>{debt?'查看负债':'全部账户'}<ChevronRight/></Button></div>
    {!hidden&&total>0&&<div className="segments" aria-hidden>{rows.map((r,i)=><div key={r.name} style={{background:color(i),flex:r.value}}/>)}</div>}
    {rows.length?<table><thead><tr><th>{debt?'欠款':'资产'}类型</th><th>金额（元）</th><th>占比</th></tr></thead>
      <tbody>{rows.map((r,i)=><tr key={r.name}><td><i style={{background:color(i)}}/>{r.name}</td><td>{amount(r.value,hidden)}</td><td>{percent(r.value,total,hidden)}</td></tr>)}</tbody>
    </table>:<p className="muted">{debt?'暂无负债账户':'添加账户后查看资产构成'}</p>}
    {debt&&<div className="ratio spread">负债率 <strong>{percent(total,assets,hidden)}</strong></div>}
  </section>
}
export function Overview({ledger,hidden,open,openExpenses}:Omit<PageProps,'save'> & {open:OpenAccounts;openExpenses:()=>void}){
  const active=ledger.accounts.filter(a=>!a.archived)
  const accountGroups=(Object.keys(categories) as Category[]).filter(c=>c!=='liability')
  const assets=accountGroups.flatMap(c=>breakdown(active.filter(a=>a.category===c),()=>categories[c][0]))
  const debts=breakdown(active.filter(a=>a.category==='liability'),a=>a.subtype)
  const total=assets.reduce((n,r)=>n+r.value,0)
  const owed=debts.reduce((n,r)=>n+r.value,0)
  const soon=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Shanghai'}).format(new Date(Date.now()+7*86400000))
  return <>
    <div className="spread page-title"><h1>家庭财务总览</h1>
      <div className="actions">
        <Button variant={active.length?'outline':'default'} onClick={()=>open('all','new')}><Plus/>添加账户</Button>
        {active.length>0&&<Button onClick={()=>open('all','review')}><RefreshCw/>更新余额</Button>}
      </div>
    </div>
    <section className="totals">
      <div>净资产（元）<strong>{amount(total-owed,hidden)}</strong><small>总资产 − 总负债</small></div>
      <div>总资产（元）<strong>{amount(total,hidden)}</strong><small>现金与存款、投资、固定资产、应收</small></div>
      <div>总负债（元）<strong>{amount(owed,hidden)}</strong><small>贷款、信用卡及其他欠款余额</small></div>
    </section>
    <div className="pair structures">
      <Panel title="资产构成" rows={assets} total={total} hidden={hidden} assets={total} debt={false} open={open}/>
      <Panel title="负债构成" rows={debts} total={owed} hidden={hidden} assets={total} debt open={open}/>
    </div>
    <ExpenseSummary expenses={ledger.expenses} loans={loanMonths(ledger)} replacementCutoffs={loanReplacementCutoffs(ledger)} hidden={hidden} open={openExpenses}/>
    {active.flatMap(a=>a.deposits.filter(d=>d.remind&&d.due<=soon).map(d=>
      <button key={d.id} className="list-row" onClick={()=>open('all',null,a.id)}><span>{a.name} · {d.name}</span>{d.due} 到期<ChevronRight/></button>))}
  </>
}

export function Investments({ledger,hidden,open}:Omit<PageProps,'save'> & {open:OpenAccounts}){
  const [split,setSplit]=useState(false)
  const accounts=ledger.accounts.filter(a=>a.category==='investment'&&!a.archived)
  const holdings=accounts.flatMap(a=>a.holdings)
  const sums=holdingTotals(holdings)
  const groups=new Map<string,number>()
  function add(name:string,value:number){groups.set(name,(groups.get(name)??0)+value)}
  for(const a of accounts){
    if(a.mode==='simple')add(a.subtype,a.balance)
    else{
      add('可用现金',a.cash??0)
      for(const h of a.holdings)add(h.subtype,valueHolding(h).value)
    }
  }
  return <>
    <div className="spread page-title"><h1>投资管理</h1><Button onClick={()=>open('investment','new')}><Plus/>添加投资账户</Button></div>
    <div className="totals">
      <div>账户总额（元）<strong>{amount(accounts.reduce((s,a)=>s+a.balance,0),hidden)}</strong></div>
      <div>持仓盈亏（元）<strong>{sums.profit===null?'—':amount(sums.profit,hidden)}</strong><small>已填成本 {sums.covered} / {holdings.length} 笔</small></div>
      <div>持仓盈亏率<strong>{sums.rate===null?'—':hidden?'••••':sums.rate.toFixed(2)+'%'}</strong></div>
    </div>
    <div className="actions"><Button variant={split?'outline':'default'} onClick={()=>setSplit(false)}>按账户</Button><Button variant={split?'default':'outline'} onClick={()=>setSplit(true)}>按类型</Button></div>
    {!accounts.length&&<p className="muted">添加投资账户后可记录总额或逐笔维护持仓。</p>}
    {split?[...groups].map(([type,value])=><div className="list-row" key={type}>{type}<strong>{amount(value,hidden)} 元</strong></div>):
      accounts.map(a=><button key={a.id} className="list-row" onClick={()=>open('all',null,a.id)}><span>{a.name}<small>{a.institution} · {a.mode==='detail'?'明细':'简易'}</small></span><strong>{amount(a.balance,hidden)} 元</strong><ChevronRight/></button>)}
  </>
}
