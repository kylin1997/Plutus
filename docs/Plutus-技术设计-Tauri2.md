# Plutus 技术设计 | Tauri 2

应用和只读 CLI 共用 Rust 贷款引擎，React 仅负责表单、预览和展示。详见[贷款详细设计](Plutus-贷款详细设计.md)。当前实现及待验证项见[贷款应用验证](Plutus-贷款应用验证.md)。

更新于 2026-12-07。以下是设计边界，Tauri 2 构建和 Apple 实机接入待验证。

## 状态归属

```mermaid
flowchart LR
    UI["React 界面与表单草稿"] -->|Tauri 业务命令| APP["Rust 应用与领域层"]
    APP -->|唯一写入者| DB["本机 SQLite<br/>当前账本、确认视图、历史、待同步队列"]
    APP <-->|提交与增量变更| BRIDGE["Apple CloudKit 适配器"]
    BRIDGE <-->|业务记录| CK["iCloud 私有记录区"]
    DB -->|一致快照| CLI["Mac 只读 CLI"]
```

图中的 SQLite 属于一台设备，iPhone 与 Mac 各有一份。CLI 复用 Rust 查询和计算规则；若签名后的容器限制访问，则查询 App 发布的 SQLite 快照。发布给 CLI 的快照也由 App 生成。

## 技术选型

| 层 | 选择 | 职责 |
| --- | --- | --- |
| 应用容器 | Tauri 2 | iOS 和 macOS 构建、系统 WebView、窗口、菜单、应用生命周期 |
| 前端 | React、TypeScript、Vite | 一个本地构建产物，按平台和窗口宽度组织界面 |
| 组件库 | shadcn/ui，选 Radix primitives 版本 | 使用可在仓库内定制的组件源码，配合 Tailwind CSS 和 Plutus 主题变量 |
| 业务及存储 | Rust、rusqlite、SQLite WAL | 金额、规则、事务、历史、待同步队列、查询和冲突 |
| Apple 系统能力 | Swift CloudKit 适配器 | 私有记录区、版本校验、系统回调与通知；UI 由 React 提供 |
| Agent CLI | 独立 Rust `plutus` | 调用与 App 同源的只读查询和 JSON 输出。已有 Python CLI 用于验证接口 |

选择 shadcn/ui 是因为表单、对话框、菜单和表格能直接复用，组件源码也能按已确认的 v3 原型调整。与使用带固定视觉语言的组件库相比，这更适合保留浅色卡片、虚线账户类型行和紧凑的 Mac 分栏。前端使用一套颜色、字号、间距和圆角变量。编辑表单、账户行、金额、分类标签和状态提示共享。iPhone 底栏、Mac 侧栏、五步建账和账户行手势由 Plutus 组合。依据：[shadcn/ui 文档](https://ui.shadcn.com/docs)、[Radix Primitives](https://www.radix-ui.com/primitives)。

## 双平台界面

| 场景 | iPhone | Mac |
| --- | --- | --- |
| 导航 | 底栏总览、资产、规划、我的；账户详情按层级进入 | 侧栏、账户列表、详情分栏；窄窗可折叠 |
| 建账 | 横向五步，点选或滚动，保留上一步和下一步 | 左侧纵向步骤，右侧列出账户类型，点选打开对话框 |
| 更新余额 | 底部 Sheet，保留关闭和保存按钮；可左滑露出更新操作 | Dialog、行菜单、工具栏与键盘 |
| 图表 | 拖动读数，辅以日期列表和区间按钮 | 触控板横向浏览、左右键选点、区间按钮 |

界面依据是 [v3 截图](design/README.md) 与 [界面设计](Plutus-界面设计方案.md)。iOS 以 17、macOS 以 14 为验证起点。底部 Sheet 需要在 WKWebView 实测安全区、软键盘弹起、焦点恢复和 VoiceOver。左滑仅在账户行内识别，保留滚动和系统边缘。系统边缘返回与拖拽关闭都要实测，所有关键操作有按钮或菜单入口。Mac 的应用级快捷键放原生菜单，表单内快捷键由 React 处理，同一操作只触发一次。

## 数据边界

React 通过 Tauri invoke 调用 Rust 的业务命令。Rust 返回已保存视图，数据变化事件只通知前端重新查询。React 管当前路由、表单草稿、筛选和显示状态。Rust 持有账本及其写入队列，每次保存原子提交余额、事件和待同步操作。Rust 对汇总金额使用整数分，持仓数量与单价使用定点十进制。跨 IPC 与 CLI 的金额用十进制字符串。

| 模块 | 管理的数据或职责 |
| --- | --- |
| 领域与查询 | 账户类型、估值、报表和余额校验。界面和 CLI 共用计算入口 |
| 本机账本 | 稳定实体 ID、SQLite 事务、本机修订号、工作与确认视图 |
| 同步服务 | 操作 ID、按实体排序、重试、确认回执、冲突候选、按账本保存拉取游标 |
| Apple 适配器 | iCloud 账户状态、CloudKit 记录系统字段、条件提交和拉取接口 |
| React 页面 | 草稿、筛选、选中账户、导航、键盘和手势；写入结果以后端回执为准 |

按业务命令调用 Rust，确保余额校验、历史和待同步操作共享一笔事务。查询与领域规则独立于 Tauri UI 和 Apple 适配器，以便 CLI 在 App 退出后复用。总览按账户余额汇总资产和负债，固定开支取自现金流计划。[领域模型与计算](Plutus-数据模型.md)

| 计划接口 | 输入与结果 |
| --- | --- |
| `get_overview`、`list_accounts`、`get_history` | 查询条件与 `working\|confirmed` 视图；返回账户、机构汇总、最近核对时间、历史和同步状态 |
| `create_account`、`record_balance` | 传入操作 ID 和余额（分）。新建时传入名称、大类和账户类型，Rust 按[账户分类表](Plutus-需求草案.md#4-建账与余额)校验组合。更新时传入账户 ID、是否更正、是否整户核对和预期本机修订号。返回已保存账户或明确错误 |
| `save_deposit`、`settle_deposit` | 存单、资金来源或支取与转存方式、支取本金、到账款是否已计入活期、实收利息和预期账户修订号。返回活期与定期合计 |
| `save_investment` | 简易总额或核对完成的现金与持仓（成本价可空）、可选收益快照、预期账户修订号。返回账户总额与更新后的明细 |
| `get_sync_status`、`request_sync`、`resolve_conflict` | 查询状态、触发一次检查、带账户 ID 和已核对的本机修订号及云端版本提交冲突选择 |

一次本机写入以操作 ID 去重。写入校验失败时，UI 保留草稿。事务成功后，UI 可立即显示本机余额与待同步状态。iCloud 确认后，Rust 在同一事务更新操作状态、确认投影和版本，再通知界面刷新。写入与回执的完整分支见 [同步与冲突](Plutus-同步与冲突.md)。

Mac 用 Tauri 单实例插件唤起现有窗口。Rust 仍为同一账本路径持有进程锁和一个写入连接，防止第二个写入者；CLI 可以并发只读。iOS 由 Rust 在进程内统一接管账本写入。两端都以 CloudKit 版本校验处理跨设备并发。单实例插件的适用范围见 [Tauri Single Instance](https://v2.tauri.app/plugin/single-instance/)。

应用仅加载打包的前端。Tauri capabilities 按平台和窗口配置需要的命令，应用即便收到无效参数也由 Rust 拒绝。文件导入导出走系统选择器及明确的业务命令。前端无需访问通用 SQL、文件系统或 Shell。参考 [Tauri Capabilities](https://v2.tauri.app/security/capabilities/)。

## iCloud 实现路径

1. iOS 用 Tauri 的 Swift mobile plugin，Rust 调用插件。macOS 用 Rust 调用链接进应用的 Apple 平台适配器，优先验证能否通过薄桥复用 Swift CloudKit 实现。iOS 的插件调用机制已查阅文档；Mac 的桥接、链接、运行时打包和生命周期回调留给设计批准后的验证。[Tauri iOS 插件](https://v2.tauri.app/develop/plugins/develop-mobile/)
2. 两端按同一 Apple 开发团队、同一 iCloud 容器及同一 CloudKit 环境配置，在用户的私有数据库内同步。适配器负责授权状态、记录区、变更游标、记录系统字段和提交回执。Rust 负责重试、去重、工作视图、确认视图和冲突状态。React 只读同步状态。[Apple iCloud 容器权限](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.icloud-container-identifiers)
3. 账本在离线时也能创建和修改。启动、回到前台、恢复网络和收到系统推送时尝试同步。推送可能延迟或合并，补拉以变更游标为准。后台调度受系统限制。同步失败保留本机记录。
4. 条件提交使用 CloudKit 记录的真实版本。适配器可用保存的记录系统字段构造更新，或取回记录后核对基线，再提交 `ifServerRecordUnchanged`。同一业务操作的账户、事件、操作回执写入同区原子提交。结果不明时先按操作 ID 查询回执。拉取的变更和新游标在本机事务中一起保存。[Apple 条件保存](https://developer.apple.com/documentation/cloudkit/ckmodifyrecordsoperation/recordsavepolicy/ifserverrecordunchanged)、[原子提交](https://developer.apple.com/documentation/cloudkit/ckmodifyrecordsoperation/isatomic)
5. 同一账户冲突时保留共同基线、本机版本和另一设备版本，由用户选择。不把两个余额相加。其他账户继续同步。用户切换 iCloud 账户时暂停上传，重新确认账本归属。详细行为见 [同步与冲突](Plutus-同步与冲突.md)。

## Mac CLI 接入

保留 `plutus accounts|summary|history|sync-status --json` 等公开命令和退出码。CLI 无需 App 常驻或网络。Mac 开发版先验证相同用户进程在 App 运行和退出时均可只读打开实际账本。CLI 使用只读 SQLite 连接及一致事务，读取工作或已确认视图。

分发验证使用最终签名配置。若应用容器会阻止外部 CLI 打开数据库，改用用户在 App 中授权的本地目录。App 在提交后以原子替换发布面向查询的 SQLite 一致快照。快照仅含 CLI 查询所需数据，按当前用户权限写入。CLI 返回快照生成时间、读取时间和同步状态，让 agent 在 App 退出后也能判断数据新鲜度。账本保存在应用目录，CloudKit 继续同步业务记录。参见 [CLI 接口](Plutus-CLI接口.md)、[Tauri App Store 签名配置](https://v2.tauri.app/distribute/app-store/)。

## 复用与验证

以当前界面方案为规格，以 HTML 原型和截图为交互参考。现有 SQLite schema、CLI 输出与回归用例用于对照。SwiftUI 工程和 Python CLI 是早期验证材料。先验证 Tauri 在 iPhone 与 Mac 的运行、同一 iCloud 容器双端互读、签名版 CLI 的读权限。

第一阶段先建立查看资产负债和核对余额所需的账本基础。投资分析与家庭财务计划依次迭代，详见 [开发计划](Plutus-开发计划.md)。
