# Plutus 开放数据格式｜草案 v0.3

## 数据存放

每台设备有独立的本机 SQLite 数据库，用于缓存已由 iCloud 确认的账户和余额历史；离线可读取。CloudKit 私有数据库是写入的确认方，按账户与历史记录同步。**不把一个 JSON 文件或整个 SQLite 文件放进 iCloud 当作同步单元。**

Mac 上的只读 CLI 查询本机 SQLite。数据库结构、计算口径和 CLI 的 JSON 输出公开并随版本维护。用户需要迁移或备份时，可按需导出 JSON；导出文件不是主存储，agent 查询不依赖它。

## 本机数据库公开结构（设计阶段）

| 表 | 主要字段 | 用途 |
| --- | --- | --- |
| `ledger` | `id`, `name`, `base_currency` | 单人账本及本位币 |
| `account` | `id`, `ledger_id`, `name`, `category`, `subtype`, `currency`, `balance_minor`, `cloud_version`, `archived_at` | 云端已确认的账户当前状态与版本 |
| `balance_change` | `id`, `account_id`, `before_minor`, `after_minor`, `confirmed_at`, `note` | 成功提交的开户余额与余额变动历史 |
| `local_sync_status` | `last_success_at`, `last_error` | 供应用与 CLI 展示本机缓存时间；CloudKit 内部令牌另存 |

正式建表语句与迁移脚本在实现时定稿并公开。主键是稳定 UUID；关联字段使用外键，必要字段建索引。SQLite 采用事务与 WAL 模式；只有应用写库，CLI 使用只读事务取得一致快照。金额以最小货币单位的有符号 64 位整数存储；负债余额按正数录入，汇总时由账户类别决定扣除方向。多币种换算规则待确认。

## 按需导出格式

- 用户主动从 iPhone 或 Mac 导出 UTF-8 `plutus.json`；该文件不参与同步，也不作为 CLI 查询来源。
- 顶层含 `schema_version` 和 `exported_at`；记录包含稳定 UUID、当前账户状态、已确认的余额变动历史及最近同步时间。
- JSON 中金额用十进制字符串，避免其他语言以浮点数读取时丢失精度；币种用 ISO 4217 代码，时间用带时区的 ISO 8601 字符串。
- 不导出 Apple ID、CloudKit 令牌、设备标识或访问凭据。导入时按稳定 ID 去重，并显式处理与现有数据的冲突。

正式发布前提供 SQLite DDL、JSON Schema、字段说明、示例数据和格式升级规则。
