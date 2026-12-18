import { useState, type FormEvent } from 'react'
import { ChevronRight, Plus } from 'lucide-react'
import { Button, Field, Modal } from './ui'
import { amount, inputMoney, parseMoney, type Change, type Expense, type LoanMonth, type PageProps } from './types'

type Frequency=Expense['frequency']
const labels={monthly:'月度',annual:'年度'}
const units={monthly:'元/月',annual:'元/年'}
const months=Array.from({length:12},(_,i)=>i+1)
export function loanMonths(ledger:PageProps['ledger']):LoanMonth[]{return ledger.loan_months}
export function loanReplacementCutoffs(ledger:PageProps['ledger']){
  return new Map(Object.entries(ledger.loan_replacements))
}
export function expenseChanges(previous: Expense, value:Expense):Change[]{
  if(previous.revision && previous.frequency==='monthly' && value.frequency==='monthly' && previous.start < value.start){
    return [{expense:{...previous,end:value.start-1}},{expense:{...value,id:crypto.randomUUID(),revision:0}}]
  }
  return [{expense:value}]
}
function Month({label,value,min=1,max=12,change}:{label:string;value:number;min?:number;max?:number;change:(month:number)=>void}){
  return <Field label={label}><select value={value} onChange={e=>change(+e.target.value)}>
    {months.filter(n=>n>=min&&n<=max).map(n=><option key={n} value={n}>{n} 月</option>)}
  </select></Field>
}
function Editor({item,month,save,close}:{item:Expense;month:number;save:PageProps['save'];close:()=>void}){
  const [frequency,setFrequency]=useState(item.frequency)
  const monthly=frequency==='monthly'
  const [start,setStart]=useState(item.revision && monthly ? Math.min(item.end,Math.max(item.start,month)) : item.start)
  const [end,setEnd]=useState(item.end)
  const [error,setError]=useState('')
  const [saving,setSaving]=useState(false)
  async function submit(e:FormEvent<HTMLFormElement>){
    e.preventDefault()
    const input=new FormData(e.currentTarget)
    try{
      const name=String(input.get('name')).trim()
      if(!name)throw new Error('请填写项目名称')
      const value={...item,name,amount:parseMoney(String(input.get('amount'))),frequency,start:monthly?start:1,end:monthly?end:12}
      setSaving(true)
      await save(expenseChanges(item,value))
      close()
    }catch(err){setError(String(err));setSaving(false)}
  }
  const [deleting,setDeleting]=useState(false)
  async function remove(){
    if(!deleting){setDeleting(true);return}
    setSaving(true)
    try{await save([{expense:{...item,deleted:true}}]);close()}
    catch(err){setError(String(err));setSaving(false)}
  }
  return <Modal title={(item.revision?'编辑':'添加')+labels[frequency]+'固定开支'} onClose={close}>
    <form onSubmit={submit}>
      <Field label="项目名称"><input name="name" maxLength={60} required defaultValue={item.name}/></Field>
      {item.revision>0&&<Field label="付款周期">
        <select value={frequency} onChange={e=>setFrequency(e.target.value as Frequency)}>
          <option value="monthly">月付</option><option value="annual">年付</option>
        </select>
      </Field>}
      <Field label={'金额（'+units[frequency]+'）'}><input required name="amount" inputMode="decimal" defaultValue={item.revision?inputMoney(item.amount):''}/></Field>
      {monthly&&<div className="pair">
        <Month label="生效月份" value={start} min={item.revision?item.start:1} max={end} change={setStart}/>
        <Month label="结束月份" value={end} min={start} max={item.revision?item.end:12} change={setEnd}/>
      </div>}
      <p className="muted">{item.year} 年有效{frequency!==item.frequency?'，更改周期将替换整条记录，请核对新周期的金额':item.revision>0&&monthly&&start>item.start?'，生效月之前的金额会保留':''}</p>
      {error&&<p role="alert">{error}</p>}
      <div className="actions">{item.revision>0&&<Button disabled={saving} variant="destructive" onClick={remove}>{deleting?'确认删除此记录':'删除项目'}</Button>}
        <Button type="submit" disabled={saving}>保存开支</Button>
      </div>
    </form>
  </Modal>
}

function expensePlan(expenses: Expense[], loans:LoanMonth[]=[], replacementCutoffs:Map<string,string>=new Map(), selectedYear?:number) {
  const [year, month] = new Intl.DateTimeFormat('sv-SE', {timeZone:'Asia/Shanghai'})
    .format(new Date()).split('-').map(Number)
  const activeYear=selectedYear??year
  const current = expenses.filter(p => !p.deleted && p.year === activeYear)
  const monthly = current.filter(p => p.frequency === 'monthly')
  const annual = current.filter(p => p.frequency === 'annual' && (!replacementCutoffs.has(p.id)||replacementCutoffs.get(p.id)! > `${activeYear}-12`))
  const relevantLoans=loans.filter(l=>l.year===activeYear)
  const monthlyTotal=(m:number)=>monthly.reduce((sum,p)=>sum+(p.start<=m&&m<=p.end&&(!replacementCutoffs.has(p.id)||replacementCutoffs.get(p.id)!>`${activeYear}-${String(m).padStart(2,'0')}`)?p.amount:0),0)+relevantLoans.filter(l=>l.month===m).reduce((sum,l)=>sum+l.amount,0)
  const thisMonth = monthlyTotal(month)
  const yearly = annual.reduce((sum, p) => sum + p.amount, 0)
  const projected = months.reduce((sum,m)=>sum+monthlyTotal(m),yearly)
  return {year:activeYear, month, monthly, annual, thisMonth, yearly, projected, loans:relevantLoans}
}

export function ExpenseSummary({expenses, loans=[], replacementCutoffs=new Map(), hidden, open}: {expenses: Expense[]; loans?:LoanMonth[]; replacementCutoffs?:Map<string,string>; hidden: boolean; open: () => void}) {
  const {thisMonth, yearly, projected} = expensePlan(expenses,loans,replacementCutoffs)
  return <section className="fixed-costs">
    <h2>固定开支</h2>
    <div>月度<strong>{amount(thisMonth, hidden)} <small>元/月</small></strong></div>
    <div>年度<strong>{amount(yearly, hidden)} <small>元/年</small></strong></div>
    <div>全年预计<strong>{amount(projected, hidden)} <small>元</small></strong></div>
    <Button variant="ghost" onClick={open}>查看明细<ChevronRight/></Button>
  </section>
}

export default function Expenses({ledger, save, hidden}: PageProps) {
  const [editing, setEditing] = useState<Expense|null>(null)
  const allLoans=loanMonths(ledger)
  const replacementCutoffs=loanReplacementCutoffs(ledger)
  const years=[...new Set([...ledger.expenses.map(e=>e.year),...allLoans.map(l=>l.year),new Date().getFullYear()])].sort((a,b)=>b-a)
  const [selectedYear,setSelectedYear]=useState<number>(new Date().getFullYear())
  const plan = expensePlan(ledger.expenses,allLoans,replacementCutoffs,selectedYear)
  const {year, month, thisMonth, yearly, projected, loans} = plan
  function add(frequency: Frequency) {
    setEditing({frequency, year, name:'', amount:0, revision:0, start:frequency==='monthly'?month:1,
      end:12, id:crypto.randomUUID(), deleted:false})
  }
  return <>
    <div className="spread page-title"><h1>固定开支</h1><div className="actions"><Field label="年度"><select aria-label="固定开支年度" value={year} onChange={e=>setSelectedYear(+e.target.value)}>{years.map(y=><option key={y} value={y}>{y} 年</option>)}</select></Field><span className="muted">仅作统计，不扣减账户余额</span></div></div>
    <section className="totals">
      <div>全年预计固定开支（元）<strong>{amount(projected, hidden)}</strong>
        <span>折合月均 {amount(Math.round(projected/12), hidden)} 元</span></div>
      <div>月度固定开支（元/月）<strong>{amount(thisMonth, hidden)}</strong><small>{month} 月生效的月付项目</small></div>
      <div>年度固定开支（元/年）<strong>{amount(yearly, hidden)}</strong><small>本年所有年付项目</small></div>
    </section>
    {hidden && <p className="muted">显示金额后可以编辑固定开支。</p>}
    <div className="pair expense-groups">
      {(['monthly','annual'] as const).map(f => <section key={f} className="card">
        <div className="spread">
          <h2>{labels[f]}固定开支</h2>
          <Button variant="outline" disabled={hidden} onClick={()=>add(f)}><Plus/>添加{labels[f]}开支</Button>
        </div>
        {!plan[f].length && <p className="muted">本年度还没有{labels[f]}固定开支。</p>}
        {plan[f].map(p => {const cutoff=replacementCutoffs.get(p.id);const replaced=cutoff!==undefined&&(f==='annual'?cutoff<=`${year}-12`:cutoff<=`${year}-${String(p.end).padStart(2,'0')}`);return <button disabled={hidden} key={p.id} className="list-row" onClick={()=>setEditing(p)}>
          <span>{p.name}<small>{f==='annual'?'每年一次':p.start+' 至 '+p.end+' 月'+(month<p.start?' · 未开始':month>p.end?' · 已结束':'')}{replaced?' · '+cutoff+' 起由贷款月供替代':''}</small></span>
          <strong>{amount(p.amount, hidden)} {units[f]}</strong><ChevronRight/>
        </button>})}
      </section>)}
    </div>
    <section className="card expense-loans">
      <h2>贷款月供</h2>
      {!loans.length&&<p className="muted">本年度没有计入固定开支的贷款月供。</p>}
      {months.map(m=>loans.filter(l=>l.month===m).map((l,i)=><div className="list-row" key={`${l.account_id}-${m}-${i}`}><span>{l.name}<small>{m} 月月供{l.replacement?' · 手工项目已从贷款关联月份起停止计入':''}</small></span><strong>{amount(l.amount,hidden)} 元</strong></div>))}
    </section>
    {editing && <Editor item={editing} month={month} save={save} close={()=>setEditing(null)}/>}
  </>
}
