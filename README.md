# Plutus

一个人的家庭财务助手，面向 iPhone 与 Mac。首版包含资产余额、投资收益、年度现金流计划、保单和用途账户；不记录逐笔收支，不提供多人共用。

当前处于设计评审。计划采用 **Tauri 2 + React + shadcn/ui**，用同一套组件支持 iPhone 底栏与 Mac 分栏。架构和 Apple 平台验证事项见 [Tauri 2 技术设计](Plutus-技术设计-Tauri2.md)。

离线可编辑，先写入本机 SQLite。联网且 iCloud 可用时自动按业务记录同步。同一账户跨设备冲突时保留两份供确认。Mac 只读 CLI 供 agent 查询，返回数据时间与待同步状态。

## 先看设计截图

![iPhone：总览、五步建账、投资](design/iphone-core.png)

![iPhone：现金流、保单、用途](design/iphone-planning.png)

![Mac 总览](design/10-mac-overview.png)

![Mac 资产分栏](design/11-mac-assets.png)

[全部截图与说明](design/README.md)

## 交互与需求

下载 [单文件交互原型 v3](Plutus-交互线框.html)，浏览器直接打开。可切换 iPhone / Mac、页面和正常/离线/冲突场景。使用虚构内存数据，刷新会重置，不读取个人数据、不连接 iCloud。

1. [完整首版需求](Plutus-需求草案.md)与[功能/验收](Plutus-功能与验收.md)
2. [双平台界面与手势](Plutus-界面设计方案.md)
3. [同步设计](Plutus-同步与冲突.md)与[数据模型](Plutus-数据模型.md)
4. [开放格式](Plutus-开放数据格式.md)、[CLI](Plutus-CLI接口.md)、[SQLite schema](Plutus-schema.sql)
5. [开发计划与进度](Plutus-开发计划.md)

界面方向已由用户确认（2026-12-01）。

Mac 总览按原有账户类型展示资产构成，单独显示应急备用金、活钱、心理账户和长期投资。首屏也显示净资产、负债构成和每月固定开支。v3.1 方案另定义了冲突核对、筛选选择、连续盘点和月报口径。[Mac 评审回归](Plutus-功能与验收.md#mac-评审回归)

## 当前验证状态

v3 原型已渲染 12 个页面的两种布局，并检查新增账户、更新余额、离线显示、分配校验和冲突选择。Tauri 实现等设计评审后开始。双平台运行、CloudKit 权限及自动同步、签名版 CLI 读取属于后续验证。

现有 SwiftUI 草稿和 Python CLI 是早期工程材料。新方案继续使用已定义的 schema、金额口径和 CLI 接口。pstack 阶段依赖与验证证据列在 [开发计划](Plutus-开发计划.md)。
