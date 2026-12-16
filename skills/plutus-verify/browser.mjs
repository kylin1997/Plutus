import { chromium, webkit } from 'playwright'
import { preview } from 'vite'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import assert from 'node:assert/strict'

const dir=realpathSync(mkdtempSync(join(tmpdir(),'plutus-test-')))
let db=join(dir,'ledger.sqlite')
let managedHome
let pickedDirectory
let updateFixture
const server=await preview({preview:{host:'127.0.0.1',port:0}})
const browser=process.env.PLUTUS_WEBKIT
  ? await webkit.launch({executablePath:process.env.WEBKIT_PATH})
  : await chromium.launch({executablePath:process.env.CHROMIUM_PATH})
const page=await browser.newPage({viewport:{width:1190,height:800}})
const errors=[]
page.on('pageerror',e=>errors.push(e.message))
page.setDefaultTimeout(10000)
const ipc=(command,args)=>{
  if(command==='pick_data_directory')return pickedDirectory ?? null
  if(command==='get_updater_info')return updateFixture?.info ?? null
  if(command==='check_for_update'){
    updateFixture.checks++
    if(updateFixture.checkError)throw new Error(updateFixture.checkError)
    return updateFixture.newVersion
  }
  if(command==='download_update'){
    updateFixture.downloads++
    return new Promise((resolve,reject)=>{updateFixture.onDownload({resolve,reject})})
  }
  if(command==='install_update'){
    updateFixture.installs++
    throw new Error('请在当前同步完成后再安装更新')
  }
  const paths=managedHome?[managedHome,'managed']:[db]
  try {
    return JSON.parse(execFileSync('ledger/target/debug/examples/verify_ui',paths,{
      input:JSON.stringify({command,args}),encoding:'utf8',stdio:['pipe','pipe','pipe'],
    }))
  }catch(error){
    throw new Error(error.stderr?.trim() || error.message)
  }
}
const cli=(command,...args)=>JSON.parse(execFileSync('ledger/target/debug/plutus',[command,...args,'--database',db,'--json'],{encoding:'utf8'})).data
await page.exposeFunction('ledgerIPC',ipc)
await page.addInitScript(()=>{
  const callbacks=new Map()
  let nextId=0
  window.__TAURI_INTERNALS__={
    transformCallback(callback){
      const id=++nextId
      callbacks.set(id,callback)
      return id
    },
    unregisterCallback(id){callbacks.delete(id)},
    async invoke(command,args){
      if(command!=='download_update')return window.ledgerIPC(command,args)
      const callback=callbacks.get(args.onProgress.id)
      callback({index:0,message:{received:50,total:100}})
      try{return await window.ledgerIPC(command,{})}
      finally{callback({end:true,index:1})}
    },
  }
})
const button=(name,scope=page)=>scope.getByRole('button',{name,exact:true})
const click=async(name,scope)=>button(name,scope).click()
const modal=page.getByRole('dialog')
const fill=(name,value)=>modal.getByLabel(name).fill(value)
const read=()=>ipc('load_ledger',{})
async function accountCategories(){
  db=join(dir,"accountCategories.sqlite")
  await page.goto(server.resolvedUrls.local[0])
  await click('添加账户')

  const groups=[['储蓄卡','网络帐户','其它'],['股票','基金','贵金属','其它投资'],['房产','汽车','其它'],['应收款'],['信用卡','贷款','应付款','其它']]
  let count=0
  for(const [idx,group] of groups.entries()){
    for(const subtype of group){
      await click(subtype,page.locator('.account-templates'))
      await fill('账户名称',subtype+(count+1))
      await fill('银行或机构','同一家银行')
      await modal.locator('input[name=balance]').fill('100.25')
      await click('保存账户')
      await modal.waitFor({state:'hidden'})
      const data=read()
      assert.equal(data.accounts[count].subtype,subtype)
      assert.equal(data.accounts[count].balance,10025)
      count++
    }
    if(idx<groups.length-1)await click('下一步')
  }
  await click('完成盘点')
  await page.reload()
  await page.getByText('701.75',{exact:true}).first().waitFor()
  assert.equal(cli('summary').net_worth_minor,'70175')
  console.log('PASS 15 account types, 5 categories, 1102.75 assets and 401 liabilities, 701.75 net')
  await click('全部资产',page.locator('nav'))
  await page.locator('.account-pick').first().click()
  await click('更新活期余额')
  await modal.locator('input[name=balance]').fill('500')
  await page.keyboard.press('Escape')
  await click('继续编辑')
  assert.equal(await modal.locator('input[name=balance]').inputValue(),'500')
  await modal.getByRole('checkbox').check()
  await click('保存余额')
  await modal.waitFor({state:'hidden'})
  assert.equal(read().history[0].reason,'更正余额')
  assert.equal(cli('summary').net_worth_minor,'110150')
  console.log('PASS unsaved input, correction and CLI')
}

async function termSettlements(){
  db=join(dir,"termSettlements.sqlite")

  for (const [mode,included] of [['withdraw',false],['principal',false],['compound',false],['principal',true],['withdraw',true]]) {
    const id=crypto.randomUUID()
    const balance=included?mode==='withdraw'?11645000:8645000:8600000
    const account={id,revision:0,name:id,category:'liquid',subtype:'储蓄卡',balance,cash:null,mode:'simple',note:'',checked_at:null,archived:false,institution:'',holdings:[],
        deposits:[{id:crypto.randomUUID(),name:'定期',principal:3000000,start:'2024-01-01',due:'2025-01-01',renew:false,remind:false,rate:'',estimated:null}]}
    ipc('save_changes',{changes:[{account,reason:'新建账户',checked:false}],operationId:crypto.randomUUID()})
    await page.goto(server.resolvedUrls.local[0])
    await click('全部资产',page.locator('nav'))
    await page.locator('.account-pick').last().click()
    await click('支取或续存')
    await modal.getByLabel('处理方式').selectOption(mode)
    if(mode!=='withdraw')await fill('新的到期日期','2027-01-01')
    await fill('实收利息','450')
    if(included)await modal.getByRole('checkbox').check()
    await click(mode==='withdraw'?'确认支取':'确认续存')
    await modal.waitFor({state:'hidden'})
    const saved=read().accounts.at(-1)
    assert.equal(saved.balance,8645000)
    assert.equal(saved.deposits[0]?.principal??0,mode==='principal'?3000000:mode==='compound'?3045000:0)
    assert.ok(!saved.deposits.some(row=>row.id===account.deposits[0].id))
    console.log('PASS',mode,'already credited',included,'balance',saved.balance)
  }
}

async function macReview(){
  db=join(dir,"macReview.sqlite")

  await page.setViewportSize({width:900,height:640})
  const changes=[['工资卡','liquid','储蓄卡',86000],['基金','investment','基金',142000],['信用卡','liability','信用卡',30000]].map(([name,category,subtype,balance])=>({account:{id:crypto.randomUUID(),name,category,subtype,balance:balance*100,revision:0,mode:'simple',cash:null,holdings:[],deposits:[],institution:'招商银行',note:'',archived:false,checked_at:null},reason:'新建账户',checked:false}))
  ipc('save_changes',{changes,operationId:crypto.randomUUID()})
  await page.goto(server.resolvedUrls.local[0])
  await click('全部资产',page.locator('nav'))
  await click('按银行或机构汇总')
  const group=page.locator('.account-group')
  for(const expected of ['228,000','30,000','198,000'])assert.ok((await group.innerText()).includes(expected))
  await page.locator('.account-pick').first().click()
  await click('固定资产')
  assert.equal(await page.locator('.account-inspector').count(),0)
  await click('全部')
  await page.locator('.account-pick').first().click()
  await page.getByLabel('搜索账户或机构').fill('没有匹配')
  assert.equal(await page.locator('.account-inspector').count(),0)
  await page.getByLabel('搜索账户或机构').fill('')
  await page.locator('.account-pick').first().click()
  await click('归档')
  await click('归档账户',modal)
  await modal.waitFor({state:'hidden'})
  assert.equal(cli('summary').net_worth_minor,'11200000')
  await click('已归档')
  await page.locator('.account-pick').first().click()
  await click('恢复账户')
  await click('恢复账户',modal)
  await modal.waitFor({state:'hidden'})
  assert.equal(cli('summary').net_worth_minor,'19800000')
  assert.equal(await page.locator('.account-inspector').count(),0)
  console.log('PASS M02 and A08')
  await click('总览')
  await click('更新余额')
  const rows=page.locator('.account-review-row')
  await rows.first().locator('button').first().focus()
  await page.keyboard.press('Enter')
  await modal.waitFor()
  await page.keyboard.press('Escape')
  await modal.waitFor({state:'hidden'})
  assert.ok(await rows.first().locator('button').first().evaluate(el=>el===document.activeElement))
  await page.keyboard.press('Enter')
  await click('确认余额未变')
  await modal.waitFor({state:'hidden'})
  await page.waitForFunction(()=>document.querySelectorAll('.account-review-row')[1].querySelector('button')===document.activeElement)
  await page.keyboard.press('Enter')
  await modal.locator('input[name=balance]').fill('140000')
  await page.keyboard.press('Enter')
  await modal.waitFor({state:'hidden'})
  await click('跳过',rows.last())
  await click('结束盘点')
  await page.getByText(/已核对 2 项 · 已跳过 1 项/).waitFor()
  assert.equal(read().accounts[2].checked_at,null)
  assert.equal(cli('summary').net_worth_minor,'19600000')
  console.log('PASS M03 and M05')
  await click('总览')
  await click('查看明细',page.locator('.fixed-costs'))
  await click('添加年度开支')
  await fill('项目名称','物业费')
  await fill('金额（元/年）','3600')
  await click('保存开支')
  const property=page.getByRole('button',{name:/物业费/})
  await property.click()
  await fill('金额（元/年）','4800')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  await property.click()
  await modal.getByLabel('付款周期').selectOption('monthly')
  await modal.getByLabel('生效月份').selectOption('11')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  assert.match(await page.locator('.totals').innerText(),/9,600/)
  await property.click()
  await modal.getByLabel('付款周期').selectOption('annual')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  assert.equal(read().expenses.length,1)
  await click('总览')
  assert.match(await page.locator('.fixed-costs').innerText(),/4,800/)
  assert.equal(cli('summary').net_worth_minor,'19600000')
  console.log('PASS M06')
}

async function migrateDataDirectory(){
  managedHome=join(dir,'managed-home')
  const target=join(dir,'Plutus 账本')
  mkdirSync(target)
  await page.evaluate(()=>localStorage.setItem('privacy','true'))
  await page.reload()
  await click('设置',page.locator('nav'))
  await page.getByRole('heading',{name:'数据',exact:true}).waitFor()
  const state=read()
  const defaultDir=state.storage.directory
  assert.equal(state.storage.hidden_amounts,true)
  await click('更改目录')
  assert.equal(await modal.count(),0)
  pickedDirectory=target
  await click('更改目录')
  await click('取消',modal)
  assert.ok(existsSync(defaultDir))
  await click('显示金额')
  await button('隐藏金额').waitFor()
  await click('总览',page.locator('nav'))
  await click('添加账户')
  await click('储蓄卡')
  await fill('账户名称','目录迁移账户')
  await fill('当前活期余额','123.45')
  await click('保存账户')
  await modal.waitFor({state:'hidden'})
  await click('设置',page.locator('nav'))
  const before=read()
  const otherFile=join(target,'其他文件.txt')
  writeFileSync(otherFile,'保留')
  await click('更改目录')
  await click('迁移并删除原数据',modal)
  await modal.getByRole('alert').waitFor()
  assert.equal(read().storage.directory,defaultDir)
  assert.ok(existsSync(otherFile))
  await click('取消',modal)
  rmSync(otherFile)
  await click('更改目录')
  await click('迁移并删除原数据',modal)
  await page.getByText('已启用新目录。',{exact:true}).waitFor()
  assert.ok(!existsSync(defaultDir))
  await page.reload()
  await click('设置',page.locator('nav'))
  const after=read()
  assert.equal(after.storage.directory,target)
  assert.equal(after.storage.hidden_amounts,false)
  assert.deepEqual(after.accounts,before.accounts)
  assert.deepEqual(after.history,before.history)
  assert.equal(after.pending,before.pending)
  const macCli=()=>JSON.parse(execFileSync('ledger/target/debug/plutus',['summary','--json'],{
    env:{...process.env,HOME:managedHome},encoding:'utf8',
  })).data
  assert.equal(macCli().net_worth_minor,'12345')
  await click('恢复默认')
  await click('迁移并删除原数据',modal)
  await page.getByText('已启用新目录。',{exact:true}).waitFor()
  assert.ok(!existsSync(target))
  assert.equal(read().storage.directory,defaultDir)
  assert.equal(macCli().net_worth_minor,'12345')
  console.log('PASS settings, directory picker cancel, target validation, migration, old directory removal, restore default and CLI')
}

async function updateReview(){
  managedHome=undefined
  updateFixture={
    info:{version:'0.2.0',enabled:true},
    newVersion:{version:'0.2.1',notes:'改进账户筛选\n保留现有账本'},
    checks:0,downloads:0,installs:0,
  }
  const downloadStarted=()=>new Promise(resolve=>{updateFixture.onDownload=resolve})
  await page.reload()
  await click('设置',page.locator('nav'))
  const software=page.locator('section').filter({has:page.getByRole('heading',{name:'软件更新',exact:true})}).last()
  await software.getByText('改进账户筛选',{exact:false}).waitFor()
  assert.equal(updateFixture.checks,1)
  assert.equal(updateFixture.downloads,0)
  assert.equal(updateFixture.installs,0)
  await page.reload()
  await click('设置',page.locator('nav'))
  await software.getByRole('heading',{name:'软件更新',exact:true}).waitFor()
  assert.equal(updateFixture.checks,1)
  updateFixture.checkError='网络暂不可用'
  await click('检查更新',software)
  await software.getByText(/网络暂不可用/).waitFor()
  updateFixture.checkError=undefined
  await click('检查更新',software)
  await click('稍后',software)
  assert.equal(updateFixture.downloads,0)
  await click('查看更新',software)
  const firstDownload=downloadStarted()
  await click('下载更新',software)
  await software.getByLabel('下载进度').waitFor()
  await click('总览',page.locator('nav'))
  await page.getByRole('heading',{name:'家庭财务总览'}).waitFor()
  await click('设置',page.locator('nav'))
  await software.getByLabel('下载进度').waitFor()
  assert.equal(updateFixture.downloads,1)
  ;(await firstDownload).reject(new Error('更新包签名无效'))
  await software.getByText(/更新包签名无效/).waitFor()
  assert.equal(await button('安装并重启',software).count(),0)
  const retry=downloadStarted()
  await click('下载更新',software)
  await software.getByLabel('下载进度').waitFor()
  ;(await retry).resolve()
  await button('安装并重启',software).waitFor()
  assert.equal(updateFixture.installs,0)
  await click('安装并重启',software)
  await page.getByText(/请在当前同步完成后再安装更新/).waitFor()
  assert.equal(updateFixture.installs,1)
  await button('安装并重启',software).waitFor()
  console.log('PASS update daily check, offline retry, defer, progress across navigation, signature error and explicit install')
}

try {
  await page.goto(server.resolvedUrls.local[0])
  await click('添加账户')
  await click('储蓄卡')
  await fill('账户名称','工资卡')
  await fill('当前活期余额','86000')
  await click('保存账户')
  await modal.waitFor({state:'hidden'})
  await click('完成盘点')
  await click('添加定期')
  await modal.getByLabel('本金来源').selectOption('transfer')
  await fill('存款名称','一年定期')
  await fill('本金（元）','30000')
  await fill('存入日期','2026-01-01')
  await fill('到期日期','2027-01-01')
  await click('保存定期')
  await click('支取或续存')
  await fill('本次支取本金','10000')
  await fill('实收利息','50')
  await click('确认支取')
  await modal.waitFor({state:'hidden'})
  assert.equal(read().accounts[0].balance,8605000)
  assert.equal(read().accounts[0].deposits[0].principal,2000000)
  await click('投资管理')
  await click('添加投资账户')
  await click('贵金属')
  await fill('账户名称','积存金')
  await modal.getByLabel('维护模式').selectOption('detail')
  await fill('当前可用现金','3660')
  await click('保存账户并添加持仓')
  await fill('持仓名称','黄金')
  await fill('持有数量','50.5')
  await fill('成本价','600')
  await fill('现价','680')
  await click('保存持仓')
  await modal.waitFor({state:'hidden'})
  assert.equal(read().accounts[1].balance,3800000)
  await click('总览')
  const fixed=page.locator('.fixed-costs')
  assert.equal(await fixed.getByRole('button').count(),1)
  await click('查看明细',fixed)
  const groups=page.locator('.expense-groups')
  assert.equal(await page.locator('nav [aria-current]').innerText(),'固定开支')
  await click('添加月度开支')
  await fill('项目名称','月供')
  await fill('金额（元/月）','6000')
  await modal.getByLabel('生效月份').selectOption('1')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  await click('添加年度开支')
  await fill('项目名称','物业费')
  await fill('金额（元/年）','3600')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  assert.match(await page.locator('.totals').innerText(),/75,600/)
  if(process.env.PLUTUS_SHOTS)await page.screenshot({path:join(process.env.PLUTUS_SHOTS,'expenses.png')})
  await page.reload()
  await page.getByText('124,050',{exact:true}).first().waitFor()
  assert.equal(cli('summary').net_worth_minor,'12405000')
  assert.match(await fixed.innerText(),/6,000/)
  assert.match(await fixed.innerText(),/3,600/)
  assert.match(await fixed.innerText(),/75,600/)
  if(process.env.PLUTUS_SHOTS)await page.screenshot({path:join(process.env.PLUTUS_SHOTS,'overview.png')})
  await click('更新余额')
  await page.getByRole('button',{name:/工资卡/}).click()
  await click('确认余额未变')
  await modal.waitFor({state:'hidden'})
  assert.ok(read().accounts[0].checked_at)
  await click('总览')
  await click('隐藏金额')
  assert.doesNotMatch(await page.locator('main').innerText(),/124,050|6,000|3,600/)
  await click('固定开支',page.locator('nav'))
  const mortgage=groups.getByRole('button',{name:/月供/})
  assert.ok(await mortgage.isDisabled())
  assert.doesNotMatch(await page.locator('main').innerText(),/6,000|3,600|75,600|6,300/)
  await click('显示金额')
  await mortgage.click()
  await modal.getByLabel('生效月份').selectOption('10')
  await fill('金额（元/月）','6200')
  await click('保存开支')
  await modal.waitFor({state:'hidden'})
  assert.match(await page.locator('.totals').innerText(),/76,200/)
  assert.match(await page.locator('.totals').innerText(),/6,350/)
  await click('总览')
  assert.match(await fixed.innerText(),/76,200/)
  const year=String(read().expenses[0].year)
  assert.equal(cli('expenses','--year',year).estimated_expense_minor,'7620000')
  assert.deepEqual(read().expenses.filter(r=>r.frequency==='monthly').map(r=>[r.start,r.end,r.amount]),[[1,9,600000],[10,12,620000]])
  assert.equal(cli('summary').net_worth_minor,'12405000')
  await click('设置',page.locator('nav'))
  const file=(name,text)=>page.locator('input[type=file]').setInputFiles({name,mimeType:'text/plain',buffer:Buffer.from(text)})
  await file('bad.csv','错误,investment,储蓄卡,3000')
  await page.getByText(/名称、类别或账户类型无效/).waitFor()
  assert.equal(read().accounts.length,2)
  await file('sample.csv','"联名,卡",liability,信用卡,150000.25')
  await button('确认导入 1 项').waitFor()
  assert.equal(read().accounts.length,2)
  await click('确认导入 1 项')
  await modal.waitFor({state:'hidden'})
  assert.equal(cli('summary').net_worth_minor,'-2595025')
  await file('sample.csv','"联名,卡",liability,信用卡,150000.25')
  await button('确认导入 0 项').waitFor()
  assert.ok(await button('确认导入 0 项').isDisabled())
  await click('关闭')
  const backup={version:1,unit:'CNY_minor',ledger:read()}
  await click('总览')
  await page.keyboard.press('Control+4')
  await groups.getByRole('button',{name:/物业费/}).click()
  await click('删除项目')
  assert.equal(read().expenses.filter(e=>e.name==='物业费').length,1)
  await click('确认删除此记录')
  await groups.getByText(/还没有年度固定开支/).waitFor()
  assert.match(await page.locator('.totals').innerText(),/72,600/)
  assert.equal(cli('expenses','--year',year).estimated_expense_minor,'7260000')
  await click('设置',page.locator('nav'))
  await file('snapshot.json',' '.repeat(16*1024*1024)+JSON.stringify(backup))
  await click('继续预检')
  const restore=modal.getByLabel('处理物业费')
  assert.equal(await restore.inputValue(),'skip')
  assert.equal(read().expenses.filter(e=>e.name==='物业费').length,0)
  await restore.selectOption({label:'恢复已删除的开支'})
  await click('确认导入 1 项')
  await modal.waitFor({state:'hidden'})
  assert.equal(read().expenses.filter(e=>e.name==='物业费').length,1)
  assert.equal(read().accounts.length,3)
  assert.equal(cli('summary').net_worth_minor,'-2595025')
  await click('导出 JSON 备份')
  await modal.getByText(/文件包含真实金额/).waitFor()
  await click('关闭')
  await click('总览')
  await page.getByText('-25,950.25',{exact:true}).waitFor()
  for(const width of [900,430,390,320]){
    await page.setViewportSize({width,height:740})
    for(const name of ['总览','全部资产','投资管理','固定开支','变动历史','设置']){
      await click(name,page.locator('nav'))
      assert.ok(await page.locator('main').evaluate(el=>el.scrollWidth<=el.clientWidth+1),name+' horizontal overflow '+width)
    }
  }
  await page.setViewportSize({width:1190,height:800})
  await accountCategories()
  await termSettlements()
  await macReview()
  await migrateDataDirectory()
  await updateReview()
  assert.deepEqual(errors,[])
  console.log('PASS: browser UI, SQLite reopen, deposits, partial withdrawal, holdings, fixed costs, reconciliation, privacy, CLI totals and compact layouts')
} catch(e){
  console.error((await page.locator('body').innerText()).slice(-1500),errors)
  throw e
} finally {
  await browser.close()
  await server.close()
  rmSync(dir,{recursive:true,force:true})
}
