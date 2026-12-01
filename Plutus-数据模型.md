# Plutus 数据模型与计算口径｜草案 v0.1

## 首版前提

单人账本；首版按人民币和手动估值设计。余额调整从云端确认时生效，不回填过去日期。应用必须联网才能创建或修改；本机 SQLite 保留已确认数据，供离线查看和 Mac CLI 查询。

## 业务实体

| 实体 | 标识和主要字段 | 说明 |
| --- | --- | --- |
| `Ledger` | `id`, `name`, `baseCurrency`, `timeZone` | 一位用户的账本；时区在创建时确定，月报按账本时区分月 |
| `Account` | `id`, `ledgerId`, `name`, `category`, `subtype`, `currency`, `balanceMinor`, `archived`, `cloudChangeTag` | 云端确认的当前账户状态。余额用最小货币单位整数存储；版本标记供条件提交 |
| `BalanceChange` | `id`, `operationId`, `accountId`, `beforeMinor`, `afterMinor`, `serverCreatedAt`, `note` | 仅记录成功提交的开户余额和余额调整；同一操作 ID 用于超时后核实 |
| `AccountChange` | `id`, `operationId`, `accountId`, `snapshotAfter`, `serverCreatedAt` | 账户名称、分类、子类型和归档状态的历史快照，供历史月报还原 |
| `SyncState` | `lastSuccessfulFetchAt`, `lastError`, `accountStatus` | 本机数据新鲜度与可用性；CloudKit 内部同步令牌另存 |

每个实体使用稳定 UUID。账户类别固定为 `liquid`、`investment`、`fixed_asset`、`receivable`、`liability`；子类型按需求草案定义。首版以 CNY 为本位币；多币种启用前需先定义汇率来源与历史汇率口径。

## 写入不变量

1. `Account.balanceMinor` 和对应 `BalanceChange` 必须作为同一云端业务操作提交。账户属性变化与对应 `AccountChange` 也如此。
2. `BalanceChange.beforeMinor` 必须等于操作所基于的云端当前余额。云端版本过期时不保存变更，并保留用户表单草稿供重新确认。
3. 历史记录追加保存，不原地覆盖。修改错误金额时提交一条新的余额调整；归档通过账户状态变化完成，历史仍可查。
4. 本机 SQLite 只接收云端已确认的结果；账户当前状态、历史和同步状态在一个本机事务中更新。Mac CLI 仅读取一致快照。
5. `operationId` 在一次用户提交的重试期间保持不变。超时后先查云端是否已有该操作，再决定重试，防止重复历史。

## 财务计算

- `totalAssets = liquid + investment + fixedAsset + receivable`
- `totalLiabilities = liability`
- `netWorth = totalAssets - totalLiabilities`
- `assetShare(category) = categoryAmount / totalAssets`，仅对四类资产求占比；总资产为零时不显示百分比。
- `liabilityRatio = totalLiabilities / totalAssets`，单独显示，可超过 100%；总资产为零时显示不可计算。
- 账户调整差额为 `afterMinor - beforeMinor`；“目标余额”和“变化额”分别显示，避免用户混淆。
- 月末余额取账本时区该月最后时刻之前已确认的最后一次账户余额；账户分类和归档状态也按当时的 `AccountChange` 还原。月度变化为本月末减上月末。
- 趋势按相同历史口径取样。无记录时不生成虚构的趋势；同一日期多次修改时取该日最后一次确认结果。

## 本机与云端映射

CloudKit 私有数据库使用一个支持原子更新的自定义记录区。`Account`、`BalanceChange`、`AccountChange` 分别对应云端记录；同一设备上的 SQLite 是这些已确认记录的本机投影。不能把 SQLite 文件或 JSON 导出文件直接作为 iCloud 同步文件。

打开编辑页时保存所见账户的云端版本。提交前获取或校验云端记录，并以“服务器记录未变化”为条件提交。若失败，拉取最新值，让用户决定是否按最新值重新提交。系统自动拉取其他设备已确认的变更；同步可能延迟，界面与 CLI 必须显示本机最近同步时间。

Apple 文档依据：[条件保存](https://developer.apple.com/documentation/cloudkit/ckmodifyrecordsoperation/recordsavepolicy/ifserverrecordunchanged)、[同区原子更新](https://developer.apple.com/documentation/cloudkit/ckmodifyrecordsoperation/isatomic)、[私有记录区](https://developer.apple.com/documentation/cloudkit/ckrecordzone)、[自动同步时机](https://developer.apple.com/documentation/cloudkit/cksyncengine-5sie5)。这些 API 的实际组合、错误返回和沙盒权限需在 Xcode 与双设备上验证。

本机缓存的可执行建表草案见 [Plutus-schema.sql](Plutus-schema.sql)。表中冗余的当前账户状态与历史表必须由应用在同一个 SQLite 事务中更新，写入前校验云端已确认的结果。
