# Plutus 数据模型与计算口径｜v1.0设计
CNY 单账本、手动估值、余额型记录。本地先保存，离线可编辑。Tauri 2 方案将本机账本交给 Rust 领域层，继续使用当前定义的实体和财务口径。

## 领域实体
| 实体 | 关键字段 | 约束 |
| --- | --- | --- |
| Ledger | id,name,baseCurrency,timeZone | 单人，报表使用账本时区 |
| Account | id,category,subtype,balanceMinor,archivedAt,localRevision,cloudChangeTag,allocationRevision | 五类；金额非负；本机修订号保护编辑；云端版本保护跨设备合并 |
| BalanceChange | id,operationId,beforeMinor,afterMinor,recordedAt,confirmedAt,status | 追加；opening/adjustment/check/resolution |
| AccountChange | accountId,operationId,属性快照,recordedAt,confirmedAt,status | 保留名称/分类/归档历史 |
| InvestmentGroup | id,name | 账户最多属于一个组，全部是视图 |
| InvestmentSnapshot | accountId,seriesId,trackingStart,profitMinor,reportedRateBps,asOf,operationId | 累计收益可负/空；不增加资产；年化机构手工口径 |
| AnnualPlan | id,year,cloudChangeTag | 每年唯一，项目修改触碰计划版本 |
| PlanItem | planId,name,kind,amountMinor,frequency,startMonth,endMonth,policyId | 同保单同年唯一链接；无实际交易 |
| Policy | name,type,company,insuredText,coverageMinor,premiumMinor,frequency,start/endDate,nextDue,status,linkedAccountId | 保额非资产，金额可空；关联账户仅说明 |
| PurposeGoal | name,targetMinor,targetDate | 目标不产生资产 |
| Allocation | goalId,accountId,amountMinor | 同目标/来源唯一，来源流动或投资；分配版本守卫 |
| ReminderPreference | entityId,daysBefore,enabled | 本设备设置，不因多设备自动重复提醒 |
| LocalOperation | operationId,aggregateKey,baseVersion,payload,dependsOn,state,recordedAt | SQLite持久outbox，顺序/幂等/重试 |
| ConfirmedRecord | entityType,id,serverVersion,canonicalPayload,confirmedAt | 云端确认投影，不能被待同步修改覆盖 |
| Conflict | id,aggregateKey,base/local/remoteSnapshots,status,resolutionOperationId | 保留两份，解决前不静默覆盖 |
| SyncState | lastSuccessfulFetchAt,lastSuccessfulPushAt,pending/conflict/error | CLI与界面显示数据新鲜度 |

稳定UUID；货币用64位最小单位整数，JSON金额用十进制字符串。实际示例金额为演示方便使用元，原生必须整数。年化率用基点或定点数，不用二进制浮点作为财务事实。

## 存储不变量
本机工作投影+事件+outbox同一SQLite事务；已同步投影独立保留。上传成功后确认投影+版本+outbox状态同一事务更新，重放后续待同步操作。未采用分支保留审计但不计入余额。关联记录以operationId分组，不假设单表UNIQUE(operationId)限制所有表只有一行。

应用是单机唯一写者，CLI 只读。JSON 字段用于单条操作或记录快照。设计 schema 的格式版本含在 DDL 中，Tauri 工程开始后以根目录 [SQLite schema](Plutus-schema.sql) 为基线。正式升级时验证迁移与回滚。

## 财务规则
- assets=liquid+fixed_asset+investment+receivable；netWorth=assets−liabilities。
- 资产构成以总资产为分母，负债构成以总负债为分母。负债率独立计算，为总负债除以总资产。分母为零显示“—”；显示值四舍五入后可能有尾差。
- 资金用途是流动资金与投资理财的分配视图，应急备用金、活钱、心理账户、长期投资引用源账户。源账户金额只计入一次资产构成。余额下降触发用途校验，超分配提示不阻断实际估值。
- 分析排除固定资产时所有分子/分母及标题保持范围一致。
- 月报按事件和属性快照重建；已同步视图按confirmedAt；本机待同步单独标暂定。无上月基线不生成虚假增长。
- 收益直接使用有起算日期的人工累计快照，不从after−before推出；缺失值不为0，异起算日合计标“各自记录以来”；年化率不平均。
- 计划年金额=每次金额×有效次数，月频范围内每月一次，年/一次性当年一次。结余=收入−支出。
- 月度固定开支合计账本当月生效的 `stable`、`monthly` 项目，每项取单月金额。年度固定开支合计账本当年的 `stable`、`annual` 项目，每项取年付金额。两类开支使用各自的金额单位，独立于账户余额。
- 年保费仅计入保费摘要，保障金额不进资产；选择关联的保费才进入年度计划，不重复。
- 分配只改变用途数据。余额下降允许已存在分配超额并提示；新分配不可超来源余额。并发校验见同步文件。

## 开放结构与实现边界
[SQLite schema](Plutus-schema.sql)包含账户历史、规划实体、本机同步队列和确认视图。现有 Swift LedgerStore 为早期验证材料。Rust 保存事务、生产 CloudKit 映射和服务端版本校验按 [开发计划](Plutus-开发计划.md)验收。
