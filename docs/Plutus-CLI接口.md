# Plutus CLI 接口

Mac 安装包包含独立的 Rust 只读程序 `/Applications/Plutus.app/Contents/Helpers/plutus`。首次运行应用并建立账本后，CLI 可离线读取 SQLite 一致快照。应用关闭时也能读取。下表使用简写 `plutus`。

## 命令

| 命令 | 当前输出 |
| --- | --- |
| `plutus status --json` | 格式版本、读取时间、最近拉取与上传时间、待同步和冲突数量 |
| `plutus accounts --json` | 账户名称、银行或机构、大类、类型、余额、最近核对时间和同步状态。储蓄卡附活期余额和定期明细。可加 `--include-archived` |
| `plutus summary --json` | 资产、负债、净资产、分类合计、资产占比和按机构汇总的资产、负债与净额 |
| `plutus history --account ID --from DATE --to DATE --json` | 余额和账户属性事件；可加 `--include-superseded` |
| `plutus expenses --year YYYY --json` | 读取指定年度的固定开支和折算合计 |
| `plutus investments --json` | 账户模式、总额、明细账户现金与持仓、持仓盈亏、机构累计收益快照。成本未知时成本和盈亏为 null，市值保留。缺失收益为 null |
| `plutus cashflow --year YYYY --json` | 年度计划与折算后的预计收入、支出、结余 |
| `plutus policies --json` | 保单信息与缴费日 |
| `plutus sync-status --json` | 与 status 相同，不自动解决冲突 |

第一阶段能在应用中维护存款、投资账户、持仓和固定开支。现金流和保单命令可读取现有表中的数据。完整规划、保单管理、收益快照录入和月报属于后续阶段。

## 共享参数与输出

参数放在子命令之后。`--database PATH` 指定 SQLite 来源。未指定时，CLI 读取 Plutus 在**设置 → 数据**中配置的当前账本。初始默认位置为 `~/Library/Application Support/com.plutus.ledger/ledger.sqlite`。JSON 是默认输出，`--json` 可显式声明。

`--projection working` 是默认值，包含本机已保存但未同步的余额。`--projection confirmed` 查询已确认的账户投影。当前投资、现金流和保单命令拒绝 confirmed 参数，返回退出码 2。它们尚未实现已确认投影。

日期采用 `YYYY-MM-DD`，按账本时区解释，起止日期均包含当天。从备份恢复的旧余额历史标有 `imported`，只出现在工作视图。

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

查询结果写入 stdout。错误以 JSON 写入 stderr。CLI 不向外部发送数据。获得账本读取权限的 agent 可以读取未遮罩的金额。

## 验证

运行 `cargo test --locked --manifest-path ledger/Cargo.toml --test cli`。测试覆盖只读权限、工作与确认视图、持仓估值、日期过滤和错误处理。[校验技能](../skills/plutus-verify/SKILL.md)另用同一账本检查界面与 CLI 汇总。
