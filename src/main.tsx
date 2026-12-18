import { useCallback, useEffect, useRef, useState } from 'react'
import {createRoot} from 'react-dom/client'
import {invoke} from '@tauri-apps/api/core'
import { Calculator, Landmark, CalendarDays, ChartNoAxesCombined, Cloud, Database, Eye, EyeOff, History, House, Settings2, Wallet } from 'lucide-react'
import './style.css'
import Expenses from './Expenses'
import Loans from './LoanPages'
import Accounts from './Accounts'
import { Overview, Investments, type OpenAccounts } from './Overview'
import Settings, { type StorageLocation } from './Settings'
import SoftwareUpdate, { useSoftwareUpdate } from './SoftwareUpdate'
import Transfer from './Transfer'
import { Button } from './ui'
import { amount, type Change, type Category, type Ledger, type Save } from './types'

const pages=[
  ['overview','总览',House],['accounts','全部资产',Wallet],['invest','投资管理',ChartNoAxesCombined],
  ['expenses','固定开支',CalendarDays],['history','变动历史',History],['settings','设置',Settings2],['loans','贷款管理',Landmark],['calculator','提前还款计算器',Calculator]
] as const
type Page=typeof pages[number][0]
type ConflictMember={key:string;local:Change|null;remote:Change|null;base:Change|null;local_at:string;remote_at:string}
type QueuedConflictOperation={id:string;at:string;changes:{key:string;before:Change|null;after:Change}[]}
type Conflict=ConflictMember & {id:string;members?:ConflictMember[];queue?:QueuedConflictOperation[]}
type Data=Ledger & {cloud:boolean;conflicts:Conflict[];storage?:StorageLocation}

function legacyPrivacy() {
  return localStorage.getItem('privacy') === 'true'
}
function describe(c:Change,hidden:boolean){
  if('expense' in c)return c.expense.name+' · '+(c.expense.deleted?'已删除':amount(c.expense.amount,hidden)+' 元')
  const a=c.account
  return [a.institution,a.name,a.archived?'已归档':amount(a.balance,hidden)+' 元',
    a.loan && [a.loan.kind, (a.loan.terms.annual_rate_ppm/10000)+'%',a.loan.terms.periods+' 期',
      a.archived?'已结清':'下次还款 '+a.loan.terms.next_due,a.loan.pending?'银行卡待核对':''].filter(Boolean).join(' · '),
    ...a.deposits.map(d=>d.name+' '+amount(d.principal,hidden)+' 元'),
    ...a.holdings.map(h=>h.name+' '+(hidden?'••••':h.quantity+' × '+h.current_price))].filter(Boolean).join(' · ')
}
function App(){
  const update = useSoftwareUpdate()
  const [page,setPage]=useState<Page>('overview')
  const [filter,setFilter]=useState<Category|'all'>('all')
  const [focus,setFocus]=useState<string>()
  const [action,setAction]=useState<'new'|'review'|null>(null)
  const [browserHidden, setBrowserHidden] = useState(legacyPrivacy)
  const [privacySaving, setPrivacySaving] = useState(false)
  const [privacyError, setPrivacyError] = useState('')
  const [ledger,setLedger]=useState<Data>()
  const [error,setError]=useState('')
  const [syncError,setSyncError]=useState('')
  const [syncing,setSyncing]=useState(false)
  const [reviewedConflicts,setReviewedConflicts]=useState<Record<string,string[]>>({})
  const [search,setSearch]=useState('')
  const activeSync=useRef(false)
  const loadSequence = useRef(0)
  const main=useRef<HTMLElement>(null)
  const hidden = ledger?.storage?.hidden_amounts ?? browserHidden
  const reload=useCallback(async()=>{
    const sequence = ++loadSequence.current
    try {
      const data = await invoke<Data>('load_ledger')
      if (sequence !== loadSequence.current) return
      if (data.storage?.hidden_amounts === null) {
        const previous = legacyPrivacy()
        try {
          await invoke('set_amount_visibility', { hidden: previous })
          data.storage.hidden_amounts = previous
        } catch (err) {
          if (sequence === loadSequence.current) setPrivacyError('保存金额显示设置失败 · ' + String(err))
        }
      }
      if (sequence !== loadSequence.current) return
      setLedger(data)
      setError('')
    } catch (err) {
      if (sequence === loadSequence.current) setError('读取账本失败 · ' + String(err))
    }
  },[])

  async function togglePrivacy() {
    const next = !hidden
    setPrivacyError('')
    if (!ledger?.storage) {
      setBrowserHidden(next)
      localStorage.setItem('privacy', String(next))
      return
    }
    setPrivacySaving(true)
    try {
      await invoke('set_amount_visibility', { hidden: next })
      setLedger(current => current?.storage ? {
        ...current,
        storage: { ...current.storage, hidden_amounts: next },
      } : current)
      await reload()
    } catch (err) {
      setPrivacyError('保存金额显示设置失败 · ' + String(err))
    } finally {
      setPrivacySaving(false)
    }
  }

  function refreshLocation(directory: string) {
    setLedger(current => current?.storage ? {
      ...current,
      storage: { ...current.storage, directory },
    } : current)
    void reload()
  }
  const synchronize=useCallback(async()=>{
    if(activeSync.current)return
    activeSync.current=true
    setSyncing(true)
    try{await invoke('synchronize');setSyncError('')}
    catch(err){setSyncError(String(err))}
    finally{await reload();setSyncing(false);activeSync.current=false}
  },[reload])
  useEffect(()=>{void reload()},[reload])
  useEffect(()=>{
    if(!ledger?.cloud)return
    const refresh=()=>{if(!document.hidden)void synchronize()}
    refresh()
    const timer=setInterval(refresh,60000)
    window.addEventListener('online',refresh)
    document.addEventListener('visibilitychange',refresh)
    return ()=>{clearInterval(timer);window.removeEventListener('online',refresh);document.removeEventListener('visibilitychange',refresh)}
  },[ledger?.cloud,synchronize])
  const save:Save=async changes=>{
    await invoke('save_changes',{changes,operationId:crypto.randomUUID()})
    await reload()
    if(ledger?.cloud)void synchronize()
  }
  async function resolve(id:string,choice:string){
    try{await invoke('resolve_conflict',{id,choice});await reload();void synchronize()}
    catch(err){await reload();setSyncError(String(err))}
  }
  function go(to:Page){
    setPage(to);setAction(null);setFilter('all');setFocus(undefined)
    main.current?.scrollTo(0,0)
  }
  const open:OpenAccounts=(category='all',next=null,id)=>{
    go('accounts');setFilter(category);setAction(next);setFocus(id)
  }
  useEffect(()=>{
    const keys=(e:KeyboardEvent)=>{
      if(!(e.ctrlKey||e.metaKey)||document.querySelector('dialog[open]'))return
      if(e.key.toLowerCase()==='n'){e.preventDefault();open('all','new')}
      const destination = pages[Number(e.key)-1]
      if(destination){e.preventDefault();go(destination[0])}
    }
    window.addEventListener('keydown',keys)
    return ()=>window.removeEventListener('keydown',keys)
  },[])
  if(!ledger)return <div className="loading">{error||'正在打开账本…'}{error&&<Button onClick={reload}>重试</Button>}</div>
  const props={ledger,save,hidden}
  const syncLabel=ledger.conflicts.length?ledger.conflicts.length+' 项冲突待核对':!ledger.cloud?'本机账本':syncing?'同步中…':syncError?'同步暂停':ledger.pending?ledger.pending+' 项待同步':'iCloud 已同步'
  return <div className="layout">
    <nav><div className="brand">Plutus</div><div className="nav-links">{[
        {label:'',items:[0]}, {label:'资产管理',items:[1,2,6]}, {label:'收支管理',items:[3]},
        {label:'财务工具',items:[7]}, {label:'',items:[4,5]},
      ].map(({label,items})=>{
        const links=items.map(i=>{
          const [id,title,Icon]=pages[i]
          return <button key={id} aria-current={page===id?'page':undefined} onClick={()=>go(id)}><Icon/>{title}</button>
        })
        return label?<details key={label} open><summary>{label}</summary>{links}</details>:links
      })}</div>
      <button className="nav-sync" onClick={()=>go('settings')}>{ledger.cloud?<Cloud/>:<Database/>}{syncLabel}</button>
    </nav>
    <main ref={main}>
      <div className="toolbar">
        <button onClick={()=>go('settings')}>我的家庭账本 · CNY</button>
        <Button variant="ghost" disabled={privacySaving} onClick={togglePrivacy} aria-label={hidden?'显示金额':'隐藏金额'}>{hidden?<EyeOff/>:<Eye/>}</Button>
      </div>
      {error&&<div role="alert">{error}<Button onClick={reload}>重试</Button></div>}
      {privacyError && <p role="alert">{privacyError}</p>}
      {page!=='settings'&&(syncError||ledger.conflicts.length>0)&&<Button variant="outline" onClick={()=>go('settings')}>{syncLabel} · 查看详情</Button>}
      {page==='overview'&&<Overview ledger={ledger} hidden={hidden} open={open} openExpenses={()=>go('expenses')}/>}
      {page==='accounts'&&<Accounts onLoan={id=>{go('loans');setFocus(id)}} key={focus} {...props} action={action} onAction={setAction} focusId={focus} filter={filter} onFilter={setFilter}/>}
      {(page==='loans'||page==='calculator')&&<Loans key={page+String(focus)} {...props} calculator={page==='calculator'} focus={focus}/>}
      {page==='invest'&&<Investments ledger={ledger} hidden={hidden} open={open}/>}
      {page==='expenses'&&<Expenses {...props}/>}
      {page==='history'&&<>
        <h1>变动历史</h1><input type="search" placeholder="搜索账户或变动类型" value={search} onChange={e=>setSearch(e.target.value)}/>
        {!ledger.history.length&&<p className="muted">建账后将在这里显示核对和变更记录。</p>}
        {ledger.history.filter(e=>(e.name+e.reason).includes(search.trim())).map(entry=>
          <div className="list-row" key={entry.id}>
            <span>{entry.name} · {entry.reason}<small>{new Date(entry.at).toLocaleString('zh-CN')}</small></span>
            <strong>{entry.before!==null&&amount(entry.before,hidden)+' → '}{amount(entry.after,hidden)} 元</strong>
          </div>)}
      </>}
      {page==='settings'&&<Settings storage={ledger.storage} onMoved={refreshLocation}
        softwareUpdate={<SoftwareUpdate update={update} installationBusy={syncing || privacySaving}/>}>
        <section className="card"><h2>{syncLabel}</h2>
          <p className="muted">{ledger.cloud?'本机保存后自动同步至 iCloud。':'数据保存在本机 SQLite。此版本仅提供本机读写，iCloud 同步需要带 Apple 授权的版本。'}</p>
          {ledger.cloud&&<Button disabled={syncing} onClick={synchronize}>检查同步</Button>}
          {syncError&&<p role="alert">{syncError}</p>}
          {ledger.conflicts.map(c=><div className="conflict" key={c.id}>
            <h2>{c.members?'核对整笔冲突':'核对两份记录'}</h2>
            {(c.members??[c]).map(member=><div key={member.key}>
              <p>上次同步 · {member.base?describe(member.base,hidden):'无记录'}</p>
              {(['local','remote'] as const).map(side=>{
                const candidate=member[side]
                const at=member[side==='local'?'local_at':'remote_at']
                return <div key={side}>
                  <p>{side==='local'?'本机':'另一设备'} · {candidate?describe(candidate,hidden):'无记录'}</p>
                  {at&&<small>{new Date(at).toLocaleString('zh-CN')}</small>}
                </div>
              })}
            </div>)}
            {!!c.queue?.length&&<div>
              <h3>逐笔核对本机待同步记录</h3>
              {c.queue.map(operation=><fieldset key={operation.id}>
                <legend>{new Date(operation.at).toLocaleString('zh-CN')}</legend>
                {operation.changes.map(change=><p key={change.key}>
                  {change.before?describe(change.before,hidden):'无记录'} → {describe(change.after,hidden)}
                </p>)}
                <label><input type="checkbox" checked={reviewedConflicts[c.id]?.includes(operation.id)??false}
                  onChange={event=>{
                    const checked=event.target.checked
                    setReviewedConflicts(current=>{
                      const reviewed=current[c.id]??[]
                      return {...current,[c.id]:checked?[...reviewed,operation.id]:reviewed.filter(id=>id!==operation.id)}
                    })
                  }}/> 已核对这笔记录</label>
              </fieldset>)}
            </div>}
            {(['local','remote'] as const).map(side=><Button key={side} variant="outline" disabled={syncing||c.queue?.some(op=>!reviewedConflicts[c.id]?.includes(op.id))} onClick={()=>resolve(c.id,side)}>
              采用{side==='local'?'本机':'另一设备'}{c.members?'整笔结果':'记录'}
            </Button>)}
          </div>)}
        </section>
        <Transfer {...props}/>
      </Settings>}
    </main>
  </div>
}
createRoot(document.getElementById('root')!).render(<App/>)
