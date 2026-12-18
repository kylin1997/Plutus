# Plutus 数据模型与计算口径｜v1.0设计

贷款以负债账户余额为唯一当前本金，条款、核对点和还款事件独立保存。详见[贷款详细设计](Plutus-贷款详细设计.md)。当前实现及待验证项见[贷款应用验证](Plutus-贷款应用验证.md)。

CNY 单账本、手动估值、余额型记录。本地先保存，离线可编辑。Tauri 2 方案将本机账本交给 Rust 领域层，继续使用当前定义的实体和财务口径。

本次允许新账本格式与旧版不兼容，详见[贷款架构评审](Plutus-贷款架构评审.md)。

## 领域实体
| 实体 | 关键字段 | 约束 |
| --- | --- | --- |
| Ledger | id,name,baseCurrency,timeZone | 单人，报表使用账本时区 |
| Account | id,name,category,subtype,balanceMinor,institution,investmentMode,cashMinor,lastCheckedAt,archivedAt,localRevision,cloudChangeTag | 大类与账户类型匹配；金额非负；本机修订号保护编辑；云端版本保护跨设备合并 |
| BalanceChange | id,operationId,beforeMinor,afterMinor,checked,recordedAt,confirmedAt,status | 追加；opening/adjustment/correction/check/resolution |
| AccountChange | accountId,operationId,属性快照,recordedAt,confirmedAt,status | 保留名称/分类/机构和归档历史 |
| TermDeposit | id,accountId,name,principalMinor,startDate,dueDate,annualRate,estimatedInterestMinor,autoRenew,remind,closedAt | 仅属储蓄卡。只汇总未结清本金 |
| Holding | id,accountId,name,code,subtype,quantity,costPrice,currentPrice | 仅属明细投资账户。成本价可空，按类型确定计量单位 |
| InvestmentGroup | id,name | 账户最多属于一个组，全部是视图 |
| InvestmentSnapshot | accountId,seriesId,trackingStart,profitMinor,reportedRateBps,asOf,operationId | 累计收益可负/空；不增加资产；年化机构手工口径 |
| AnnualPlan | id,year,cloudChangeTag | 每年唯一，项目修改触碰计划版本 |
| PlanItem | planId,name,kind,amountMinor,frequency,startMonth,endMonth,policyId | 同保单同年唯一链接；无实际交易 |
| Policy | name,type,company,insuredText,coverageMinor,premiumMinor,frequency,start/endDate,nextDue,status,linkedAccountId | 保额非资产，金额可空；关联账户仅说明 |
| ReminderPreference | entityId,daysBefore,enabled | 本设备设置，不因多设备自动重复提醒 |
| LocalOperation | operationId,aggregateKey,baseVersion,payload,dependsOn,state,recordedAt | SQLite持久outbox，顺序/幂等/重试 |
| ConfirmedRecord | entityType,id,serverVersion,canonicalPayload,confirmedAt | 云端确认投影，不能被待同步修改覆盖 |
| Conflict | id,aggregateKey,base/local/remoteSnapshots,status,resolutionOperationId | 保留两份，解决前不静默覆盖 |
| SyncState | lastSuccessfulFetchAt,lastSuccessfulPushAt,pending/conflict/error | CLI与界面显示数据新鲜度 |

稳定UUID；货币用64位最小单位整数，JSON金额用十进制字符串。实际示例金额为演示方便使用元，原生必须整数。年化率用基点或定点数，不用二进制浮点作为财务事实。

## 账户分类
`category` 保存稳定的类别 ID，`subtype` 保存该大类下的账户类型，取值和显示顺序见[账户分类表](Plutus-需求草案.md#4-建账与余额)。例如，“支付宝”的 `category` 为 `liquid`，`subtype` 为“网络帐户”。账户名称和投资分组独立于类型。

按大类和类型组合校验及汇总。同名的“其它”只计入各自的大类。账户属性快照保留当时的组合。账户明细变化时，`account_change.details_json` 记录当次变更后的存款或持仓快照。

机构名去除首尾空格后精确匹配。按机构分别汇总未归档账户的资产、负债、净额，未填机构的单列。机构名称写入账户属性历史。账户更正追加 correction 事件，保留原记录。整户核对事件标记 checked，以其记录时间更新 lastCheckedAt。未核对时为空，云端确认时间独立保存。

### 明细与账户余额
- 储蓄卡的活期余额等于卡内余额减未结清定期本金。更新活期时保留定期，重算卡内总额。从活期转存只改变组成。全额支取或续存关闭旧存单。部分支取扣减本金，原存期不变，清除旧预估利息。按支取本金和实收利息更新活期，已包含到账款时保留活期。部分支取前后快照与支取本金、实收利息、是否已计入活期一并记入 `account_change.details_json`，存单仍保持未结清。
- 简易投资账户直接维护余额。明细投资账户维护现金和持仓，余额为两者合计。家庭总览只读账户余额。简易转明细草稿不参与统计、同步或导出，确认时模式、现金和持仓与余额一起保存。
- 数量和单位价格保留十进制精度。按每笔持仓分别计算成本和市值，四舍五入到分后汇总。成本价缺失时成本和盈亏均为空，市值仍计入账户。仅以成本已知的持仓汇总盈亏和成本。贵金属的数量为克，单价为元/克。持仓盈亏和机构累计收益独立，见[投资口径](Plutus-需求草案.md#5-投资口径)。

## 存储不变量
本机工作投影+事件+outbox同一SQLite事务；已同步投影独立保留。上传成功后确认投影+版本+outbox状态同一事务更新，重放后续待同步操作。未采用分支保留审计但不计入余额。关联记录以operationId分组，不假设单表UNIQUE(operationId)限制所有表只有一行。

应用是单机唯一写者，CLI 只读。JSON 字段用于单条操作或记录快照。设计 schema 的格式版本含在 DDL 中，Tauri 工程开始后以根目录 [SQLite schema](Plutus-schema.sql) 为基线。正式升级时验证迁移与回滚。

## 财务规则
- assets=liquid+investment+fixed_asset+receivable；netWorth=assets−liabilities。
- 资产构成以总资产为分母，负债构成以总负债为分母。负债率独立计算，为总负债除以总资产。分母为零显示“—”；显示值四舍五入后可能有尾差。
- 分析排除固定资产时所有分子/分母及标题保持范围一致。
- 月报按事件和属性快照重建；已同步视图按confirmedAt；本机待同步单独标暂定。无上月基线不生成虚假增长。
- 账户累计收益直接使用有起算日期的人工累计快照，不从after−before推出；缺失值不为0，异起算日合计标“各自记录以来”；年化率不平均。
- 计划年金额=每次金额×有效次数，月频范围内每月一次，年/一次性当年一次。结余=收入−支出。
- 月度固定开支合计账本当月生效的 `stable`、`monthly` 项目，每项取单月金额。年度固定开支合计账本当年的 `stable`、`annual` 项目，每项取年付金额。两类开支仅在所属年度生效。月付调价以生效月份拆成不重叠的时段，独立于账户余额。
- 年保费仅计入保费摘要，保障金额不进资产；选择关联的保费才进入年度计划，不重复。

## 开放结构与实现边界
[SQLite schema](Plutus-schema.sql)包含账户历史、规划实体、本机同步队列和确认视图。现有 Swift LedgerStore 为早期验证材料。Rust 保存事务、生产 CloudKit 映射和服务端版本校验按 [开发计划](Plutus-开发计划.md)验收。
