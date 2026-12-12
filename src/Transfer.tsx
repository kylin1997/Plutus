import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { type Change, type Category, type PageProps, categories, parseMoney, amount } from './types'
import { Button, Modal } from './ui'

function importedChanges(text:string): Change[] {
  if(text.trimStart().startsWith('{')){
    const file=JSON.parse(text)
    if(file.version!==1||file.unit!=='CNY_minor'||!Array.isArray(file.ledger?.accounts)||!Array.isArray(file.ledger?.expenses))throw new Error('请使用 Plutus 账户快照')
    return [...file.ledger.accounts.map((account:unknown)=>({account:{...Object(account),revision:0},reason:'导入账户',checked:false})),
      ...file.ledger.expenses.map((expense:unknown)=>({expense:{...Object(expense),revision:0}}))]
  }
  return text.trim().split(/\r?\n/).map((row,i)=>{
    const fields=row.split(',').map(cell=>cell.trim())
    const [name,key,subtype,raw]=fields
    const category=key as Category
    if(fields.length!==4||!name||!Object.hasOwn(categories,key)||!categories[category].slice(1).some(t=>t===subtype))throw new Error('第 '+(i+1)+' 行的名称、类别或账户类型无效')
    return {account:{id:crypto.randomUUID(),name,category,subtype,balance:parseMoney(raw),revision:0,mode:'simple',cash:null,holdings:[],deposits:[],institution:'',note:'',archived:false,checked_at:null},reason:'导入账户',checked:false}
  })
}
export default function Transfer({ledger,save,hidden}:PageProps){
  const [message,setMessage]=useState('')
  const [preview,setPreview]=useState<Change[]>([])
  const [busy,setBusy]=useState(false)
  async function read(file:File){
    try{
      setMessage('')
      if(file.size>16*1024*1024)throw new Error('文件超过 16 MB')
      const changes=importedChanges(await file.text())
      const existing=new Set([...ledger.accounts,...ledger.expenses].map(a=>a.id))
      for(const c of changes){
        const row='account' in c?c.account:c.expense
        if(typeof row.name!=='string'||!row.name.trim()||!row.id||existing.has(row.id))throw new Error('存在缺失或重复的记录编号，请核对后重新导入')
        existing.add(row.id)
        if('account' in c&&(!Object.hasOwn(categories,c.account.category)||!categories[c.account.category].slice(1).some(k=>k===c.account.subtype)))throw new Error('账户类别与类型不匹配')
      }
      if(!changes.length)throw new Error('文件中没有记录')
      setPreview(changes)
    }catch(error){setMessage(String(error))}
  }
  async function commit(){
    setBusy(true)
    try{await save(preview);setMessage('已导入 '+preview.length+' 项')}
    catch(error){setMessage(String(error))}
    finally{setPreview([]);setBusy(false)}
  }
  return <div className="card">
    <h2>导入与导出</h2>
    <p className="muted">CSV 每行填写名称、类别 ID、账户类型、余额（元），用英文逗号分隔。例：支付宝,liquid,网络帐户,5000</p>
    <p className="muted">JSON 快照含账户、固定开支与历史金额。导入时恢复账户与开支的当前值，重新建立历史。</p>
    <div className="actions"><label className="btn outline">选择文件<input className="file-picker" type="file" accept=".json,.csv" onChange={e=>{const f=e.currentTarget.files?.[0];if(f)void read(f);e.currentTarget.value=''}}/></label>
      <Button disabled={hidden} onClick={async()=>{
        try{if(await invoke<boolean>('export_ledger'))setMessage('已导出账本快照')}catch(error){setMessage(String(error))}
      }}>导出 JSON 快照</Button></div>
    {message&&<p role="status">{message}</p>}
    {!!preview.length&&<Modal title="导入预览" onClose={()=>setPreview([])}>
      {preview.map(c=>'account' in c?<div key={c.account.id} className="list-row">{c.account.name} · {c.account.subtype}<strong>{amount(c.account.balance,hidden)}</strong></div>:<div key={c.expense.id} className="list-row">{c.expense.name}<strong>{amount(c.expense.amount,hidden)}</strong></div>)}
      <Button disabled={busy} onClick={commit}>确认导入 {preview.length} 项</Button>
    </Modal>}
  </div>
}
