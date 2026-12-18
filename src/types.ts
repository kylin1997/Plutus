import type { Profile, Schedule, LoanMonth } from "./loans"
export type { LoanMonth } from "./loans"
export type Category = 'liquid' | 'investment' | 'fixed_asset' | 'receivable' | 'liability'
export const categories = {
  liquid: ['现金与存款', '储蓄卡', '网络帐户', '其它'],
  investment: ['投资', '股票', '基金', '贵金属', '其它投资'],
  fixed_asset: ['固定资产', '房产', '汽车', '其它'],
  receivable: ['应收', '应收款'],
  liability: ['负债', '信用卡', '贷款', '应付款', '其它'],
} as const
// Monetary amounts are integer cents. Quantity and prices use decimal strings.
export interface Holding {
  id: string
  name: string
  code: string
  subtype: string
  quantity: string
  cost_price: string | null
  current_price: string
}
export interface Deposit {
  id: string
  name: string
  principal: number
  start: string
  due: string
  rate: string
  estimated: number | null
  renew: boolean
  remind: boolean
}
export interface Account {
  loan?: Profile | null
  id: string
  revision: number
  category: Category
  subtype: string
  name: string
  institution: string
  note: string
  balance: number
  archived: boolean
  checked_at: string | null
  mode: 'simple' | 'detail'
  cash: number | null
  holdings: Holding[]
  deposits: Deposit[]
}
export interface Expense {
  id: string
  revision: number
  name: string
  amount: number
  frequency: 'monthly' | 'annual'
  year: number
  start: number
  end: number
  deleted: boolean
}
export interface Entry {
  id: string
  account_id: string
  name: string
  before: number | null
  after: number
  at: string
  reason: string
}
export interface Ledger {
  schedules: Record<string, Schedule>
  loan_months: LoanMonth[]
  loan_replacements:Record<string,string>
  accounts: Account[]
  expenses: Expense[]
  deleted_expenses?: Record<string,number>
  history: Entry[]
  pending: number
}
export type Change = {account:Account, reason:string, checked:boolean, settlement?:{id:string;principal:number;interest:number;mode:'withdraw'|'principal'|'compound';included:boolean}} | {expense:Expense}
export type Save = (changes:Change[])=>Promise<void>
export interface PageProps {ledger: Ledger; save: Save; hidden: boolean}
export const amount = (cents:number, hidden=false) => hidden ? '••••' :
  (cents/100).toLocaleString('zh-CN',{maximumFractionDigits:2,minimumFractionDigits:cents%100 ? 2 : 0})
export function parseMoney(raw:string) {
  if(!/^\d{1,10}(\.\d{1,2})?$/.test(raw.trim())) throw new Error('请输入有效金额，最多两位小数')
  const [whole, fraction=''] = raw.trim().split('.')
  return Number(whole)*100 + Number(fraction.padEnd(2,'0'))
}
export const inputMoney = (cents:number) => String(cents/100)
