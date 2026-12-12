# Plutus v3 设计截图

截图来自 HTML 原型的实际渲染，使用虚构数据。下方 01–14 为 v3 系列截图，10 号是当时修订的 Mac 总览。

## Mac 现状评审

- [交互原型](../Plutus-Mac现状分析原型.html) 默认打开 [Mac 总览](17-mac-overview-first-screen.png)，侧栏可进入现状分析。
- [月度与年度固定开支明细](18-mac-fixed-expenses.png) 展示从总览点开两类开支后的界面。

## 图片概览
- [iPhone：总览 / 五步建账 / 投资](iphone-core.png)
- [iPhone：年度现金流 / 保单 / 用途账户](iphone-planning.png)
- [Mac 总览](10-mac-overview.png)
- [Mac 账户列表与详情](11-mac-assets.png)

## 单页
| 截图 | 页面 |
| --- | --- |
| [01](01-iphone-overview.png) | iPhone财务总览，向下可滚动到保单与用途 |
| [02](02-iphone-onboarding.png) | 五步资产建账 |
| [03](03-iphone-investment.png) | 投资管理与人工累计收益 |
| [04](04-iphone-cashflow.png) | 年度现金流计划 |
| [05](05-iphone-insurance.png) | 保单档案 |
| [06](06-iphone-goals.png) | 用途目标与分配 |
| [07](07-iphone-assets.png) | 分类账户列表 |
| [08](08-iphone-update.png) | 更新余额sheet |
| [09](09-iphone-offline.png) | 离线保存后待同步状态 |
| [10](10-mac-overview.png) | Mac 总览，按类型展示资产构成，单列资金用途和每月固定开支 |
| [11](11-mac-assets.png) | Mac账户分栏 |
| [12](12-mac-cashflow.png) | Mac收入/支出并排 |
| [13](13-mac-onboarding.png) | Mac建账步骤栏 |
| [14](14-mac-conflict.png) | 本机/另一设备余额冲突选择 |

## 演示覆盖
已连接的交互包括路由、五步模板、新增账户、余额保存、投资快照输入、计划增改、保单建档/关联、用途目标及分配、隐私隐藏、分类/搜索、简单CSV预览和演示JSON导出。金额/计划摘要随内存数据更新。

原型有限模拟：同步状态与冲突没有后端；历史只有本次会话；投资起算日重置的历史序列、完整导入迁移、系统通知、原生手势、深色/动态字体、全部时间范围与历史月历尚需原生实现。保单表单仅以年缴演示。原型包含多个阶段的页面，第一阶段以 [需求范围](../Plutus-需求草案.md#3-第一阶段评审范围) 为准。
