# Plutus 开放数据格式｜v1.0设计

贷款扩展、核对点和历史进入新版备份，未来计划按需重算。详见[贷款详细设计](Plutus-贷款详细设计.md)。当前实现及待验证项见[贷款应用验证](Plutus-贷款应用验证.md)。

本机SQLite保存结构化业务数据、已同步投影、待同步操作和冲突副本；CloudKit逐业务记录同步。绝不把整个SQLite或单JSON放进iCloud作为同步单元。JSON仅用于记录载荷与按需交换。

## 本机版 0.1.0

当前本机数据以 SQLite 为准。初始化时，Rust 在基础 schema 上增加固定开支版本表 `expense_revision`、幂等回执表 `save_receipt` 和本机导入历史表 `import_history`。见 [账本初始化](../ledger/src/lib.rs)。

[备份实现](../ledger/src/transfer.rs)导出工作视图。顶层字段包含 `version=1`、`unit=CNY_minor`、`projection=working`、`exported_at`、`last_successful_sync_at`、`pending_count`、`conflict_count` 和 `ledger`。账本包含 `accounts`、`expenses`、`history` 和 `pending`。备份中的金额是以分计的整数，持仓价格与数量为十进制字符串。CLI 返回以分计的金额字符串。

备份用于恢复当前业务数据。导入文件上限 16 MiB。新账户可以恢复余额历史及最近核对时间。历史归档留在当前设备。未确认草稿、凭据、同步队列、冲突候选和云端游标不进入备份。已有账户默认跳过，选择更正后保留原有历史。CSV 导出未归档账户的名称、类别 ID、类型和余额，金额以元计。导入预检和提交使用同一套账本校验，预检事务会回滚。

## 后续格式设计

以下内容描述长期交换协议目标。当前程序支持的字段和限制见上节。

### 公开结构
DDL见[Plutus-schema.sql](Plutus-schema.sql)，领域语义见[数据模型](Plutus-数据模型.md)。表涵盖ledger、account、balance_change、account_change、term_deposit、holding、investment_group、investment_snapshot、annual_plan、plan_item、policy、local_operation、confirmed_record、sync_conflict、local_sync_status。设备通知偏好保存在独立本机设置中，不进入财务汇总。

金额使用最小货币单位整数，JSON交换时为十进制字符串；币种ISO4217；UUID稳定；时间ISO8601带时区。账户余额不负，累计收益可负；未填写金额为null，不自动补0。

### 导出与导入
导出版本化JSON全量备份，另有CSV账户摘要。顶层含schema_version、exported_at、projection、last_successful_sync_at、pending_count、conflict_count、entities及events。默认导出本机工作视图，必须标记尚未同步和冲突；也可选仅已同步视图。
不导出Apple ID、CloudKit令牌、凭据；公开导出中去除云端内部版本标记，保留业务UUID和操作关联供去重。

账户记录同时保留 `category` 和 `subtype`，分别对应[账户分类表](Plutus-需求草案.md#4-建账与余额)的类别 ID 和账户类型。导入时逐行校验组合，缺失或不匹配时提示修正。

HTML 原型的演示 CSV 每行依次填写名称、类别 ID、账户类型、余额（元），不含表头。例如 `支付宝,liquid,网络帐户,5000`。CSV 中的储蓄卡金额记入活期，投资账户按简易模式导入。完整存单和持仓使用 JSON 交换，按账户 ID 关联。汇总金额用分，数量、年利率和单位价格用十进制字符串，单位价格以元计。导入前验证明细与账户合计。JSON 保留机构、最近核对时间、余额更正和部分支取记录。单位成本价未知时为 null，禁止替换为零。未确认的持仓草稿不进入备份。

导入先校验版本、金额、日期、引用、重复ID并预览影响。已有ID不盲覆盖；提供跳过或作为新更正。旧备份operationId不得直接重放为新的云端操作；创建新的导入操作并记录sourceId。完整恢复需映射账户/保单/计划依赖，按依赖顺序同步。

### Agent 读取
CLI 在只读事务中查询本机 SQLite。默认工作视图标记待同步和冲突，可选确认视图。数据库格式有版本号，CLI 遇到不兼容版本会停止查询。
Mac 签名版验证直接读库权限。若应用容器隔离账本，由 App 向用户授权的目录发布查询用 SQLite 快照，CLI 返回快照时间。正式发布前补 JSON Schema、示例导出和迁移说明。见 [Tauri 2 技术设计](Plutus-技术设计-Tauri2.md)。
