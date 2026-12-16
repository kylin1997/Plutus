import { useCallback, useEffect, useRef, useState } from 'react'
import {createRoot} from 'react-dom/client'
import {invoke} from '@tauri-apps/api/core'
import { CalendarDays, ChartNoAxesCombined, Cloud, Database, Eye, EyeOff, History, House, Settings2, Wallet } from 'lucide-react'
import './style.css'
import Expenses from './Expenses'
import Accounts from './Accounts'
import { Overview, Investments, type OpenAccounts } from './Overview'
import Settings, { type StorageLocation } from './Settings'
import SoftwareUpdate, { useSoftwareUpdate } from './SoftwareUpdate'
import Transfer from './Transfer'
import { Button } from './ui'
import { amount, type Change, type Category, type Ledger, type Save } from './types'

const pages=[
  ['overview','总览',House],['accounts','全部资产',Wallet],['invest','投资管理',ChartNoAxesCombined],
  ['expenses','固定开支',CalendarDays],['history','变动历史',History],['settings','设置',Settings2]
] as const
type Page=typeof pages[number][0]
type Conflict={id:string;local:Change;remote:Change;base:Change|null;local_at:string;remote_at:string}
type Data=Ledger & {cloud:boolean;conflicts:Conflict[];storage?:StorageLocation}

function legacyPrivacy() {
  return localStorage.getItem('privacy') === 'true'
}
function describe(c:Change,hidden:boolean){
  if('expense' in c)return c.expense.name+' · '+(c.expense.deleted?'已删除':amount(c.expense.amount,hidden)+' 元')
  const a=c.account
  return [a.institution,a.name,a.archived?'已归档':amount(a.balance,hidden)+' 元',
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
    <nav><div className="brand">Plutus</div><div className="nav-links">{pages.map(([id,title,Icon])=>
      <button key={id} aria-current={page===id?'page':undefined} onClick={()=>go(id)}><Icon/>{title}</button>)}</div>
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
      {page==='accounts'&&<Accounts key={focus} {...props} action={action} onAction={setAction} focusId={focus} filter={filter} onFilter={setFilter}/>}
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
            <h2>核对两份记录</h2><p>上次同步 · {c.base?describe(c.base,hidden):'无记录'}</p>
            {(['local','remote'] as const).map(side=><div key={side}><p>{describe(c[side],hidden)}</p>
              <small>{new Date(c[side==='local'?'local_at':'remote_at']).toLocaleString('zh-CN')}</small>
              <Button variant="outline" disabled={syncing} onClick={()=>resolve(c.id,side)}>采用{side==='local'?'本机':'另一设备'}记录</Button></div>)}
          </div>)}
        </section>
        <Transfer {...props}/>
      </Settings>}
    </main>
  </div>
}
createRoot(document.getElementById('root')!).render(<App/>)
