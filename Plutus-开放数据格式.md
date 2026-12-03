# Plutus 开放数据格式｜v1.0设计
本机SQLite保存结构化业务数据、已同步投影、待同步操作和冲突副本；CloudKit逐业务记录同步。绝不把整个SQLite或单JSON放进iCloud作为同步单元。JSON仅用于记录载荷与按需交换。

## 公开结构
DDL见[Plutus-schema.sql](Plutus-schema.sql)，领域语义见[数据模型](Plutus-数据模型.md)。表涵盖ledger、account、balance_change、account_change、investment_group、investment_snapshot、annual_plan、plan_item、policy、purpose_goal、allocation、local_operation、confirmed_record、sync_conflict、local_sync_status。设备通知偏好保存在独立本机设置中，不进入财务汇总。

金额使用最小货币单位整数，JSON交换时为十进制字符串；币种ISO4217；UUID稳定；时间ISO8601带时区。账户余额不负，累计收益可负；未填写金额为null，不自动补0。

## 导出与导入
导出版本化JSON全量备份，另有CSV账户摘要。顶层含schema_version、exported_at、projection、last_successful_sync_at、pending_count、conflict_count、entities及events。默认导出本机工作视图，必须标记尚未同步和冲突；也可选仅已同步视图。
不导出Apple ID、CloudKit令牌、凭据；公开导出中去除云端内部版本标记，保留业务UUID和操作关联供去重。

导入先校验版本、金额、日期、引用、重复ID并预览影响。已有ID不盲覆盖；提供跳过或作为新更正。旧备份operationId不得直接重放为新的云端操作；创建新的导入操作并记录sourceId。完整恢复需映射账户/保单/计划/用途依赖，按依赖顺序同步。

## Agent读取
CLI 在只读事务中查询本机 SQLite。默认工作视图标记待同步和冲突，可选确认视图。数据库格式有版本号，CLI 遇到不兼容版本会停止查询。
Mac 签名版验证直接读库权限。若应用容器隔离账本，由 App 向用户授权的目录发布查询用 SQLite 快照，CLI 返回快照时间。正式发布前补 JSON Schema、示例导出和迁移说明。见 [Tauri 2 技术设计](Plutus-技术设计-Tauri2.md)。
