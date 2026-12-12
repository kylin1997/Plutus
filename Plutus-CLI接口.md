# Plutus CLI 接口

最终的 `plutus` 设计为独立 Rust 只读程序，与 App 共享查询与 JSON 语义。它查询本机 SQLite 一致快照，无需应用在运行或联网。已有 `bin/plutus` 是 Python 3.9 以上的接口验证实现。

## 命令

| 命令 | 当前输出 |
| --- | --- |
| `plutus status --json` | 格式版本、读取时间、最近拉取与上传时间、待同步和冲突数量 |
| `plutus accounts --json` | 账户名称、银行或机构、大类、类型、余额、最近核对时间和同步状态。储蓄卡附活期余额和定期明细。可加 `--include-archived` |
| `plutus summary --json` | 资产、负债、净资产、分类合计、资产占比和按机构汇总的资产、负债与净额 |
| `plutus history --account ID --from DATE --to DATE --json` | 余额和账户属性事件；可加 `--include-superseded` |
| `plutus report --month YYYY-MM --json` | 按云端确认时间还原月末资产；本机待同步变化单列 |
| `plutus investments --json` | 账户模式、总额、明细账户现金与持仓、持仓盈亏、机构累计收益快照。成本未知时成本和盈亏为 null，市值保留。缺失收益为 null |
| `plutus cashflow --year YYYY --json` | 年度计划与折算后的预计收入、支出、结余 |
| `plutus policies --json` | 保单信息与缴费日 |
| `plutus sync-status --json` | 与 status 相同，不自动解决冲突 |

存单和持仓字段为目标接口设计。投资、现金流和保单命令可读取已有 schema 数据。对应原生录入与同步尚未实现，这些命令不证明完整模块可用。保单的年度计划关联摘要和冲突详情属于后续完善内容。

## 共享参数与输出

参数放在子命令之后。`--database PATH` 指定 SQLite 来源。现有 Python CLI 默认读 `~/Library/Application Support/Plutus/ledger.sqlite`。Tauri 版将根据最终应用标识定位开发版账本；若分发权限隔离账本，则读取用户授权目录中的 SQLite 查询快照，并返回快照生成时间。两种路径的分发验证见 [Tauri 2 技术设计](Plutus-技术设计-Tauri2.md)。JSON 是默认输出，`--json` 可显式声明。

`--projection working` 是默认值，包含本机已保存但未同步的余额。`--projection confirmed` 查询已确认的账户投影。当前投资、现金流和保单命令拒绝 confirmed 参数，返回退出码 2。它们尚未实现已确认投影。

日期采用 `YYYY-MM-DD`，按账本时区解释，起止日期均包含当天。月报按账本时区的月边界查询云端确认历史；首月没有上月数据时，变化量为 null。

每次查询返回 `schema_version`、`projection`、`local_read_at`、`last_successful_sync_at`、`last_successful_fetch_at`、`last_successful_push_at`、`pending_count`、`failed_count`、`conflict_count`、`is_provisional` 和 `data`。`last_successful_sync_at` 当前指最近成功拉取，上传时间单独保留。

账户查询结果中的 `category` 和 `subtype` 对应[账户分类表](Plutus-需求草案.md#4-建账与余额)的类别 ID 和账户类型。汇总按大类区分同名的“其它”。

金额字段以 `_minor` 结尾，使用最小货币单位的十进制字符串。持仓数量和单位价格采用十进制字符串，附计量单位。比率是展示值。无资产时负债率为 null。CLI 不将余额差当作投资收益，不平均各账户年化率。

## 退出码

| 退出码 | 含义 |
| --- | --- |
| 0 | 查询成功，待同步或冲突通过输出字段提示 |
| 2 | 参数无效或当前命令不支持指定投影 |
| 3 | 数据库不存在或不可读取，不创建文件 |
| 4 | 格式版本不兼容或数据库损坏 |

stdout 仅输出查询结果。业务诊断通过 stderr 输出 JSON；命令行解析错误使用 argparse 的 stderr 文本。CLI 不向外部发送数据。

## 验证边界

现有 CLI 测试使用 Python 构造的数据库检查读写并存、月边界和确认投影隔离。后续验收用签名的 Tauri 应用实际新增、修改并重开账本，再在终端用独立 CLI 查询。读取权限、金额字符串及待同步提示都要核对。
