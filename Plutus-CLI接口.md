# Plutus CLI 接口｜草案 v0.3

Mac 上的 agent 通过只读 `plutus` 命令查询本机 SQLite 数据库。CLI 不需要应用正在打开，也不直接查询 CloudKit。应用和 CLI 以同一用户的授权共享数据目录访问数据库；正式打包时验证 macOS 沙盒和签名配置。

| 命令 | 返回内容 |
| --- | --- |
| `plutus status --json` | 本机数据库版本、上次成功同步时间、最近错误 |
| `plutus accounts --json` | 账户列表、类别、币种、归档状态、最近确认的余额 |
| `plutus summary --json` | 总资产、总负债、净资产、类别汇总和结果完整性 |
| `plutus history --account <id> --from <date> --to <date> --json` | 指定范围内已成功提交的余额变动 |
| `plutus report --month YYYY-MM --json` | 月末资产负债与月度变化 |

`--account`、`--from`、`--to` 是可选过滤条件。`--json` 输出稳定的机器可读结构，stdout 只含结果，诊断信息写 stderr。结果包含 `schema_version`、`local_read_at` 和 `last_successful_sync_at`。CLI 读取的是本机已确认的缓存，可能落后于云端；agent 应根据同步时间判断数据是否足够新。

CLI 通过 SQLite 只读事务读取一致快照，不写入应用数据库，不发起同步，不解决冲突。数据库文件放在本机应用数据目录，绝不直接放在 iCloud Drive 中同步。只有同一 Mac 用户和已获本机文件访问权限的 agent 能执行查询；CLI 本身不向外发送数据。

退出码：`0` 成功；`2` 参数错误；`3` 本机数据库不存在或不可读；`4` 数据库格式不受支持或损坏。错误输出不包含账本明细。
