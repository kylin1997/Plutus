# Plutus

一个人的家庭财务助手，面向 iPhone 与 Mac。产品分三个阶段：看清家庭财务现状、做智能投资分析、制定家庭财务计划。当前只评审第一阶段。

当前处于设计评审。计划采用 **Tauri 2 + React + shadcn/ui**，用同一套组件支持 iPhone 底栏与 Mac 分栏。架构和 Apple 平台验证事项见 [Tauri 2 技术设计](Plutus-技术设计-Tauri2.md)。

离线可编辑，先写入本机 SQLite。联网且 iCloud 可用时自动按业务记录同步。同一账户跨设备冲突时保留两份供确认。Mac 只读 CLI 供 agent 查询，返回数据时间与待同步状态。

## 先看设计截图

![iPhone：总览、五步建账、投资](design/iphone-core.png)

![iPhone：规划、现金流、保单](design/iphone-planning.png)

![Mac 总览](design/17-mac-overview-first-screen.png)

![Mac 资产分栏](design/11-mac-assets.png)

[储蓄卡明细](design/24-iphone-savings.png) · [投资管理](design/21-mac-investment.png) · [黄金持仓](design/23-iphone-gold.png) · [全部截图](design/README.md)

## 交互与需求

[添加账户](design/README.md#添加账户)时，先选现金与存款、投资、固定资产、应收或负债，再选[账户类型](Plutus-需求草案.md#4-建账与余额)。

账户可按银行或机构汇总，按需核对并保留更正历史。储蓄卡可维护活期和多笔定期，支持提前和部分支取。投资账户可选简易或明细模式。[投资管理](Plutus-需求草案.md#5-投资口径)可查看股票、基金、黄金等持仓的成本、市值和盈亏。

Mac 评审可直接查看[最新总览截图](design/17-mac-overview-first-screen.png)和[固定开支明细](design/18-mac-fixed-expenses.png)，也可下载 [Mac 交互原型](Plutus-Mac现状分析原型.html)后在浏览器打开。原型默认显示总览，侧栏可进入现状分析。

[单文件交互原型 v3](Plutus-交互线框.html)保留 iPhone 与 Mac 的早期设计供对照。原型使用虚构数据，刷新后重置。

1. [产品需求与阶段范围](Plutus-需求草案.md)和[功能验收](Plutus-功能与验收.md)
2. [双平台界面与手势](Plutus-界面设计方案.md)
3. [同步设计](Plutus-同步与冲突.md)与[数据模型](Plutus-数据模型.md)
4. [开放格式](Plutus-开放数据格式.md)、[CLI](Plutus-CLI接口.md)、[SQLite schema](Plutus-schema.sql)
5. [开发计划与进度](Plutus-开发计划.md)

界面方向已由用户确认（2026-12-01）。

Mac 总览先展示净资产、总资产和总负债，再并排显示资产构成与负债构成。固定开支仅在当年生效，按月付、年付分别汇总，可从首页进入各自的明细。[Mac 评审回归](Plutus-功能与验收.md#mac-评审回归)

## 当前验证状态

v3 原型已在 iPhone 和 Mac 两种布局检查新增账户、更新余额、离线显示和冲突选择。Tauri 实现等设计评审后开始。双平台运行、CloudKit 权限及自动同步、签名版 CLI 读取属于后续验证。

现有 SwiftUI 草稿和 Python CLI 是早期工程材料。新方案继续使用已定义的 schema、金额口径和 CLI 接口。pstack 阶段依赖与验证证据列在 [开发计划](Plutus-开发计划.md)。
