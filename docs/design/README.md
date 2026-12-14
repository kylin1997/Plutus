# Plutus v3 设计截图

截图来自 HTML 原型的实际渲染，使用虚构数据。两份原型共用[账户分类规则](../Plutus-需求草案.md#4-建账与余额)。下方 01–14 为 v3 系列截图，10 号是当时修订的 Mac 总览。

## Mac 现状评审

- [交互原型](../Plutus-Mac现状分析原型.html) 默认打开 [Mac 总览](17-mac-overview-first-screen.png)，侧栏可进入现状分析。
- [月度与年度固定开支明细](18-mac-fixed-expenses.png) 展示从总览点开两类开支后的界面。

## 添加账户

| 平台 | 选择账户类型 | 填写名称和余额 |
| --- | --- | --- |
| iPhone | [现金与存款](02-iphone-onboarding.png) | [网络帐户 · 支付宝](19-iphone-add-account.png) |
| Mac | [投资](13-mac-onboarding.png) | [贵金属 · 积存金](20-mac-add-account.png) |

[按银行或机构汇总](26-mac-bank.png)展示各机构的资产、负债和净额，可返回类别视图。

## 存款与投资

- [储蓄卡明细](24-iphone-savings.png)显示活期和定期本金。点开[定期存单](25-iphone-term.png)核对利息、支取或转存。[部分支取](27-iphone-withdraw.png)可预览活期、剩余定期和合计。
- [Mac 投资管理](21-mac-investment.png)同时展示简易和明细账户。点选黄金可在 [Mac](22-mac-gold.png) 或 [iPhone](23-iphone-gold.png) 上核对克数、成本价、现价和盈亏。成本可留空。[切换模式时的明细草稿](28-mac-draft.png)在确认前不改变原余额。

## 图片概览
- [iPhone：总览 / 五步建账 / 投资](iphone-core.png)
- [iPhone：规划首页 / 年度现金流 / 保单](iphone-planning.png)
- [Mac 总览](10-mac-overview.png)
- [Mac 账户列表与详情](11-mac-assets.png)

## 单页
| 截图 | 页面 |
| --- | --- |
| [01](01-iphone-overview.png) | iPhone财务总览，向下可滚动到保单提醒 |
| [02](02-iphone-onboarding.png) | 添加账户，按大类选择账户类型 |
| [03](03-iphone-investment.png) | 投资管理与持仓盈亏 |
| [04](04-iphone-cashflow.png) | 年度现金流计划 |
| [05](05-iphone-insurance.png) | 保单档案 |
| [06](06-iphone-planning.png) | 规划首页 |
| [07](07-iphone-assets.png) | 分类账户列表 |
| [08](08-iphone-update.png) | 更新储蓄卡活期余额 |
| [09](09-iphone-offline.png) | 离线保存后待同步状态 |
| [10](10-mac-overview.png) | Mac 总览，按类型展示资产构成，单列每月固定开支 |
| [11](11-mac-assets.png) | Mac账户分栏 |
| [12](12-mac-cashflow.png) | Mac收入/支出并排 |
| [13](13-mac-onboarding.png) | Mac 添加账户与五步分类 |
| [14](14-mac-conflict.png) | 本机/另一设备余额冲突选择 |

## 演示覆盖
已连接的交互包括路由、五步建账、按类型新增账户、活期与定期维护、持仓估值、批量更新、机构收益记录、计划增改、保单建档/关联、隐私隐藏、分类/搜索、简单CSV预览和演示JSON导出。金额/计划摘要随内存数据更新。

原型有限模拟：同步状态与冲突没有后端；历史只有本次会话；投资起算日重置的历史序列、完整导入迁移、系统通知、原生手势、深色/动态字体、全部时间范围与历史月历尚需原生实现。保单表单仅以年缴演示。原型包含多个阶段的页面，第一阶段以 [需求范围](../Plutus-需求草案.md#3-第一阶段评审范围) 为准。
