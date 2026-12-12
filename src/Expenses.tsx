import { useState, type FormEvent } from 'react'
import { ChevronRight, Plus } from 'lucide-react'
import { Button, Field, Modal } from './ui'
import { amount, inputMoney, parseMoney, type Change, type Expense, type PageProps } from './types'

type Frequency=Expense['frequency']
const labels={monthly:'月度',annual:'年度'}
const units={monthly:'元/月',annual:'元/年'}
const months=Array.from({length:12},(_,i)=>i+1)
export function expenseChanges(previous: Expense, value:Expense):Change[]{
  if(previous.revision && previous.frequency==='monthly' && previous.start < value.start){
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
  const monthly=item.frequency==='monthly'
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
      const value={...item,name,amount:parseMoney(String(input.get('amount'))),start,end}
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
  return <Modal title={(item.revision?'编辑':'添加')+labels[item.frequency]+'固定开支'} onClose={close}>
    <form onSubmit={submit}>
      <Field label="项目名称"><input name="name" maxLength={60} required defaultValue={item.name}/></Field>
      <Field label={'金额（'+units[item.frequency]+'）'}><input required name="amount" inputMode="decimal" defaultValue={item.revision?inputMoney(item.amount):''}/></Field>
      {monthly&&<div className="pair">
        <Month label="生效月份" value={start} min={item.revision?item.start:1} max={end} change={setStart}/>
        <Month label="结束月份" value={end} min={start} max={item.revision?item.end:12} change={setEnd}/>
      </div>}
      <p className="muted">{item.year} 年有效{item.revision>0&&start>item.start?'，生效月之前的金额会保留':''}</p>
      {error&&<p role="alert">{error}</p>}
      <div className="actions">{item.revision>0&&<Button disabled={saving} variant="destructive" onClick={remove}>{deleting?'确认删除此记录':'删除项目'}</Button>}
        <Button type="submit" disabled={saving}>保存开支</Button>
      </div>
    </form>
  </Modal>
}
export default function Expenses({ledger,save,hidden}:{ledger:PageProps['ledger'];save:PageProps['save'];hidden:boolean}){
  const [frequency,setFrequency]=useState<Frequency|null>(null)
  const [editing,setEditing]=useState<Expense|null>(null)
  const [year,month]=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Shanghai'}).format(new Date()).split('-').map(Number)
  const current=ledger.expenses.filter(p=>!p.deleted&&p.year===year)
  function total(freq:Frequency){
    return current.filter(p=>p.frequency===freq&&(freq==='annual'||p.start<=month&&month<=p.end)).reduce((s,p)=>s+p.amount,0)
  }
  const rows=current.filter(p=>p.frequency===frequency)
  return <section className="fixed-costs">
    <h2>固定开支</h2>
    {(['monthly','annual'] as const).map(f=><button key={f} onClick={()=>setFrequency(f)}>
      <span>{labels[f]}</span><strong>{amount(total(f),hidden)} <small>{units[f]}</small></strong><ChevronRight/>
    </button>)}
    {frequency&&!editing&&<Modal title={labels[frequency]+'固定开支'} onClose={()=>setFrequency(null)}>
      <p className="muted">{year} 年{frequency==='monthly'?month+' 月':''} · 合计 {amount(total(frequency),hidden)} {units[frequency]}</p>
      {!rows.length&&<p>本年度还没有{labels[frequency]}固定开支。</p>}
      {rows.map(p=><button disabled={hidden} key={p.id} className="list-row" onClick={()=>setEditing(p)}>
        <span>{p.name}{frequency==='monthly'&&<small>{p.start} 至 {p.end} 月</small>}</span>
        <strong>{amount(p.amount,hidden)} {units[frequency]}</strong><ChevronRight/>
      </button>)}
      {hidden?<p>显示金额后可以编辑固定开支。</p>:<div className="actions"><Button onClick={()=>setEditing({frequency,year,name:'',amount:0,revision:0,start:frequency==='monthly'?month:1,end:12,id:crypto.randomUUID(),deleted:false})}><Plus/>添加{labels[frequency]}开支</Button></div>}
    </Modal>}
    {editing&&<Editor item={editing} month={month} save={save} close={()=>setEditing(null)}/>}
  </section>
}
