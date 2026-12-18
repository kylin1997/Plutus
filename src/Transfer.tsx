import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { parse } from 'csv-parse/browser/esm/sync'
import { type Account, type Change, type Category, type Entry, type Expense, type Ledger, type PageProps, categories, parseMoney, amount } from './types'
import { Button, Modal } from './ui'

type Row = {change:Change; match?:Change; duplicate:boolean; restore?:boolean}
type Decision = 'create' | 'skip' | 'correct'
type Format = 'json' | 'csv'
function csvChanges(text:string):Change[]{
  const records:string[][]=parse(text,{bom:true,trim:true,skip_empty_lines:true})
  return records.map((fields,i)=>{
    const [name,key,subtype,raw]=fields
    const category=key as Category
    if(fields.length!==4||!name||!Object.hasOwn(categories,key)||!categories[category].slice(1).some(t=>t===subtype))throw new Error('第 '+(i+1)+' 行的名称、类别或账户类型无效')
    return {account:{id:crypto.randomUUID(),name,category,subtype,balance:parseMoney(raw),revision:0,mode:'simple',cash:null,holdings:[],deposits:[],institution:'',note:'',archived:false,checked_at:null},reason:'导入账户',checked:false}
  })
}
function jsonChanges(text:string,ledger:Ledger):{changes:Change[]; loanRestore:boolean}{
  const file=JSON.parse(text)
  if((file.version!==1&&file.version!==2)||file.unit!=='CNY_minor'||!Array.isArray(file.ledger?.accounts)||!Array.isArray(file.ledger?.expenses)||!Array.isArray(file.ledger?.history))throw new Error('请使用 Plutus 账本备份')
  const loanRestore=file.version===2
  if(!loanRestore&&file.ledger.accounts.some((account:Account)=>account.loan!=null))throw new Error('贷款数据需要第 2 版备份')
  if(loanRestore&&(ledger.accounts.length||ledger.expenses.length||ledger.history.length||Object.keys(ledger.deleted_expenses??{}).length))throw new Error('贷款备份只能恢复到空账本')
  const groups=new Map<string,Entry[]>()
  for(const account of file.ledger.accounts)groups.set(account.id,[])
  for(const entry of file.ledger.history){
    const group=groups.get(entry.account_id)
    if(!group)throw new Error('历史记录缺少关联账户')
    group.push(entry)
  }
  const changes:Change[]=[...file.ledger.accounts.map((account:Account)=>({account:{...account,revision:0},history:groups.get(account.id),reason:'导入账户',checked:false})),
    ...file.ledger.expenses.map((expense:Expense)=>({expense:{...expense,revision:0}}))]
  return {changes,loanRestore}
}
function matchRows(text:string,ledger:Ledger):{rows:Row[]; loanRestore:boolean}{
  const json=text.trimStart().startsWith('{')
  const {changes,loanRestore}=json?jsonChanges(text,ledger):{changes:csvChanges(text),loanRestore:false}
  const ids=new Set<string>()
  if(!changes.length)throw new Error('文件中没有记录')
  const rows=changes.map((change):Row=>{
    const item='account' in change?change.account:change.expense
    if(!item.id||ids.has(item.id))throw new Error('文件中存在缺失或重复的记录编号')
    ids.add(item.id)
    if('expense' in change){
      const old=ledger.expenses.find(e=>e.id===item.id)
      if(change.expense.deleted)throw new Error('备份中含已删除的开支')
      const deleted=ledger.deleted_expenses?.[item.id]
      const revision=old?.revision??deleted
      return {change,duplicate:!!revision,restore:!!deleted,match:revision?{expense:{...change.expense,revision}}:undefined}
    }
    const a=change.account
    const matches=ledger.accounts.filter(o=>json?o.id===a.id:o.name===a.name&&o.category===a.category&&o.subtype===a.subtype)
    const old=matches[0]
    const canCorrect=matches.length===1&&old.category===a.category&&old.subtype===a.subtype&&
      old.mode===a.mode&&!old.loan&&!a.loan&&(json||!old.deposits.length)
    const match=canCorrect?{account:{...(json?a:old),id:old.id,revision:old.revision,balance:a.balance,archived:old.archived},reason:'导入更正',checked:false}:undefined
    return {change,match,duplicate:matches.length>0}
  })
  return {rows,loanRestore}
}
export default function Transfer({ledger,save,hidden}:PageProps){
  const [message,setMessage]=useState('')
  const [preview,setPreview]=useState<Row[]>([])
  const [loanRestore,setLoanRestore]=useState(false)
  const [choices,setChoices]=useState<Decision[]>([])
  const [format,setFormat]=useState<Format>()
  const [busy,setBusy]=useState(false)
  const [large,setLarge]=useState<File>()
  const selected=preview.flatMap((row,i)=>choices[i]==='create'?[row.change]:choices[i]==='correct'&&row.match?[row.match]:[])
  async function read(file:File){
    try{
      setBusy(true)
      setMessage('')
      setLarge(undefined)
      setPreview([])
      const {rows,loanRestore}=matchRows(await file.text(),ledger)
      const edits=rows.flatMap(r=>r.match?[r.match]:r.duplicate?[]:[r.change])
      if(edits.length)await invoke('validate_import',{changes:edits})
      setLoanRestore(loanRestore)
      setPreview(rows)
      setChoices(rows.map(row=>row.duplicate?'skip':'create'))
    }catch(error){setMessage(String(error))}
    finally{setBusy(false)}
  }
  async function commit(){
    setBusy(true)
    try{
      await save(selected)
      setMessage((loanRestore?'已恢复 ':'已导入 ')+selected.length+' 项')
      setPreview([])
    }catch(error){setMessage(String(error))}
    finally{setBusy(false)}
  }
  async function write(){
    setBusy(true)
    try{
      setMessage('')
      if(await invoke<boolean>('export_ledger',{format}))setMessage(format==='json'?'已导出账本备份':'已导出账户摘要')
    }catch(error){setMessage(String(error))}
    finally{setBusy(false);setFormat(undefined)}
  }
  return <section className="card">
    <h2>导入与导出</h2>
    <p className="muted">CSV 每行填写名称、类别 ID、账户类型、余额（元），用英文逗号分隔。例：支付宝,liquid,网络帐户,5000</p>
    <p className="muted">JSON 可恢复账户、定期、持仓、余额历史和固定开支。贷款备份须完整恢复到空账本。CSV 仅含账户摘要，导入时按活期或简易余额处理。</p>
    <div className="actions"><label className="btn outline">选择文件<input disabled={busy||hidden} className="file-picker" type="file" accept=".json,.csv" onChange={e=>{const f=e.currentTarget.files?.[0];if(f){if(f.size>16*1024*1024)setLarge(f);else void read(f)}e.currentTarget.value=''}}/></label>
      <Button disabled={busy||hidden} onClick={()=>setFormat('json')}>导出 JSON 备份</Button>
      <Button variant="outline" disabled={busy||hidden} onClick={()=>setFormat('csv')}>导出 CSV 摘要</Button></div>
    {hidden&&<p>显示金额后可导入或导出账本。</p>}
    {message&&!preview.length&&<p role="status">{message}</p>}
    {large&&<Modal title="读取较大的账本文件？" onClose={()=>setLarge(undefined)}>
      <p>文件约 {Math.ceil(large.size/1024/1024)} MB，检查可能需要一些时间。请确认文件来源可信。</p>
      <Button onClick={()=>read(large)}>继续预检</Button>
    </Modal>}
    {format&&<Modal title="确认导出" onClose={()=>setFormat(undefined)}>
      <p>文件包含真实金额和账户名称，请妥善保存。{format==='csv'?'账户摘要不含持仓与变动历史。':'备份包含本机尚未同步的数据。'}</p>
      <Button disabled={busy} onClick={write}>选择保存位置</Button>
    </Modal>}
    {!!preview.length&&<Modal title={loanRestore?'恢复贷款备份':'导入预览'} onClose={()=>{if(!busy)setPreview([])}}>
      <p>{loanRestore?'备份中的账户、历史和关联将一并恢复。':'已有记录默认跳过。选择更正会以文件内容更新对应记录，保留原有历史。'}</p>
      {preview.map(({change:c,match,duplicate,restore},i)=>{
        const item='account' in c?c.account:c.expense
        return <div key={item.id} className="list-row"><span>{item.name}<small>{'account' in c?c.account.subtype:c.expense.year+' 年固定开支'}</small></span>
          <strong>{amount('account' in c?c.account.balance:c.expense.amount,hidden)}</strong>
          {!loanRestore&&<select disabled={busy} aria-label={'处理'+item.name} value={choices[i]} onChange={e=>setChoices(choices.map((v,j)=>i===j?e.target.value as Decision:v))}>
            {!duplicate&&<option value="create">新建</option>}
            {match&&<option value="correct">{restore?'恢复已删除的开支':'更正已有记录'}</option>}
            <option value="skip">{restore?'已删除，跳过':duplicate?'已存在，跳过':'跳过'}</option>
          </select>}
        </div>
      })}
      {message&&<p role="alert">{message}</p>}
      <Button disabled={busy||!selected.length} onClick={commit}>{loanRestore?'确认恢复':'确认导入'} {selected.length} 项</Button>
    </Modal>}
  </section>
}
