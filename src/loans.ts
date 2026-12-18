import { invoke } from '@tauri-apps/api/core'

export type Method='Annuity'|'EqualPrincipal'|'InterestOnly'
export type Strategy='Reduce'|'Shorten'|'Settle'
export interface RateChange {effective:string;annual_rate_ppm:number}
export interface Loan {
  principal:number;periods:number;annual_rate_ppm:number;method:Method
  next_due:string;contract_day:number;regular_amount:number|null;changes:RateChange[]
}
export interface Installment {
  number:number;due:string;annual_rate_ppm:number;opening:number
  principal:number;interest:number;payment:number;closing:number
}
export interface Schedule {rows:Installment[];total_interest:number}
export interface Scenario {after_period:number;amount:number;fee:number;strategy:Strategy}
export interface Simulation {baseline:Schedule;revised:Schedule;updated:Loan|null;net_saving:number;cash_required:number}
export interface LoanEvent {
  id:string;kind:'open'|'edit'|'rate'|'payment'|'prepay'|'close'|'restore'|'card'
  date:string;before:Loan|null;after:Loan;principal:number;interest:number;fee:number;debit:number
  strategy:Strategy|null;card:string|null;card_balance:number|null;corrects:string|null;regular:boolean;linked?:boolean|null;linked_from?:string|null;replacement?:string|null
}
export interface Profile {
  kind:string;terms:Loan;linked:boolean;card:string|null;pending:boolean
  events:LoanEvent[];replacement:string|null;linked_from:string
}
export interface LoanMonth {account_id:string;name:string;year:number;month:number;amount:number;replacement:string|null}
export const schedule=(loan:Loan)=>invoke<Schedule>('loan_schedule',{loan})
export const simulate=(loan:Loan,scenario:Scenario)=>invoke<Simulation>('loan_simulate',{loan,scenario})
