# Plutus 贡献、迭代与发布规约

本规约适用于代码、原型、设计、文档和发布准备。它采用 GitHub Flow 的轻量分支模型：从可发布主干创建短期分支，以 PR 完成评审和自动检查，合并后清理分支。产品阶段与依赖仍以 [Plutus-开发计划.md](docs/Plutus-开发计划.md)为准。

Agent 应先阅读 [AGENTS.md](AGENTS.md)，再按本文件执行；用户明确要求的例外须在 PR 或交付说明中记录。

## 1. 分支模型

### 主干

- `main` 是唯一默认分支、可发布基线和所有短期分支的来源。
- `main` 必须保持可构建、文档与行为一致；禁止直接 commit、force-push 或删除。
- 所有变更通过 PR 进入 `main`，至少 1 名维护者批准，并通过要求的检查。
- 不新建长期 `develop` 分支，也不建立多版本并行开发的 Git Flow 分支体系。

### 短期分支

命名格式：`<type>/<P编号或主题>-<kebab-case>`。

| 类型 | 用途 | 示例 |
| --- | --- | --- |
| `feat/` | 新功能或页面 | `feat/P1-tauri-shell` |
| `fix/` | 缺陷修复 | `fix/P2-balance-rounding` |
| `docs/` | 需求、验收、技术或发布文档 | `docs/P3-sync-review` |
| `design/` | 设计与原型评审 | `design/product-design-v2` |
| `test/` | 测试或性能验证 | `test/P4-report-perf` |
| `chore/` | 工程与发布准备 | `chore/ci-release-checks` |

规则：

- 一条分支只对应一个可独立验收的工作项和一个 PR。
- 分支名用小写英文字母、数字和连字符；P1–P7 按开发计划编号。
- `review/product-design-v1` 是现有、明确批准的设计评审分支例外。评审结论合入后应关闭并删除该分支，不让它演化成 `develop`。
- `release/*`、`hotfix/*` 仅用于经批准的发布冻结或紧急修复，从对应基线创建，发布完成后删除，不长期存在。
- 合并或关闭 PR 后立即删除本地和远端源分支；仍有未合并工作的分支必须保留并在清单中说明目标 PR。

### 多分支整理

当出现大量分支时：

1. 运行 `git fetch --prune`、`git branch -a -vv`，并逐条对应 Issue/PR。
2. 标记四类状态：待评审、有未合并反馈、已合并待删除、废弃待确认。
3. 已合并或废弃分支经维护者确认后删除；有活跃 PR 的分支保留；无法判断归属的分支先询问，不按名称猜测。
4. 长期保留的分支必须写明用途、负责人和退出条件。

## 2. 迭代节奏与任务生命周期

按 [Plutus-开发计划.md](docs/Plutus-开发计划.md)的 P1–P7 分阶段推进。一次 PR 完成该阶段中一个可独立验收的工作项，避免把不同阶段或不同问题捆绑在一起。

标准生命周期：

1. 认领或创建工作项，确认阶段、验收编号和双平台影响。
2. `git fetch origin && git switch main && git pull --ff-only`，从最新 `main` 创建短期分支。
3. 实现、补充测试、同步文档，并保留可复核的验证证据。
4. 按 [.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md)填写 PR；未完成或需早期反馈时使用 Draft。
5. 处理评审意见；检查通过后由维护者合并。
6. 更新开发计划中的勾选、基线或结果，删除源分支。

阶段依赖：

- P1：双平台 Tauri 2 最小验证和性能基线，依赖设计确认。
- P2：本地资产、建账、CLI，依赖 P1 的设计确认与基线。
- P3：自动同步与冲突，依赖 P2。
- P4：投资分析与账本报表，依赖 P3；交付阶段须单独确认。
- P5：固定开支、年度现金流与保单，依赖 P3 的版本校验和原子提交。
- P7：按本阶段交付范围执行发布验收，依赖功能验收和性能基线对比。

长任务拆成多个可独立合并的 PR。未完成能力使用 feature flag 或配置隐藏，不让分支长期偏离 `main`。同步 `main` 时优先 rebase 自己的短期分支；已公开且多人协作的分支避免改写历史，改用 merge 并保留决定理由。

## 3. 提交规范

采用 Conventional Commits 1.0.0：

```text
<type>[optional scope][!]: <description>

[optional body]

[optional footer(s)]
```

允许的类型：

- `feat`：新增功能，通常对应 SemVer MINOR。
- `fix`：修复缺陷，通常对应 SemVer PATCH。
- `docs`：仅文档变更。
- `test`：新增或修改测试。
- `refactor`：不改变外部行为的结构调整。
- `perf`：性能优化。
- `build`：构建系统或依赖变更。
- `ci`：CI 配置变更。
- `chore`：其它维护工作。

建议 scope：`tauri`、`cli`、`sync`、`ledger`、`ui`、`docs`、`ci`、`release` 或 `P1`–`P7`。描述简短、明确，使用祈使语气；中文描述可用，但结构必须保留。示例：

```text
feat(P2): 增加储蓄卡部分支取
fix(sync): 去重超时回执
docs(P7): 补充签名版发布验收清单
feat(cli)!: 变更余额查询输出结构
```

破坏性变更使用 `!` 或 `BREAKING CHANGE:` footer，并说明迁移方式。每个提交应是独立、完整、可回滚的变更；不要把无关重构、格式调整和业务功能混在一个提交里。

## 4. Pull Request 规则

- 标题使用 Conventional Commits 格式，与分支工作项一致。
- 正文必须包含：问题与目标、变更摘要、关联阶段/工作项、验收编号、测试环境与命令、截图或日志证据、文档同步、风险与回滚、发布影响。
- 验收编号引用 [Plutus-功能与验收.md](docs/Plutus-功能与验收.md)；P1–P7 的基线与结果记录在 [Plutus-开发计划.md](docs/Plutus-开发计划.md)。
- 至少 1 名维护者批准；要求的检查全部通过；所有对话解决；无未解决冲突后合并。
- 常规变更使用 squash 合并，保持主干历史线性。大型评审变更可由维护者明确选择 rebase 或 merge，并在 PR 中说明理由。
- 涉及产品口径、验收、数据模型、同步、CLI 或架构时，相关 Markdown 必须同 PR 更新，不接受“之后补文档”。
- 合并后删除源分支。关闭而不合并的 PR 也要清理源分支或标注保留原因。
- 不要把合并、部署或发布视为同一动作；发布按第 5 节单独执行。

## 5. 发版规范

### 版本与标签

采用 SemVer 2.0.0：`MAJOR.MINOR.PATCH`。

- 设计/原型阶段：`v0.x.y-alpha.N`。
- 第一阶段可验收构建：`v0.1.0-beta.N`。
- 正式第一阶段：`v0.1.0`。
- `feat` 提升 MINOR，`fix` 提升 PATCH，破坏性变更提升 MAJOR；预发布版本不视为正式里程碑。
- 仅在 `main` 的候选提交上创建 annotated tag，例如 `git tag -a v0.1.0-beta.1 -m "Plutus phase 1 beta 1"`。
- 推送 tag 后在 GitHub 创建 Release，附变更摘要、已知问题、安装/升级说明、验收证据与构建产物校验信息。
- 已推送的 tag 不得移动或删除；错误版本通过新的 PATCH 版本纠正。

### 发布前检查

按 [Plutus-开发计划.md](docs/Plutus-开发计划.md)的 P7 核对：

- 本阶段功能与 [Plutus-功能与验收.md](docs/Plutus-功能与验收.md)对应编号全部通过。
- iPhone 与 Mac 双平台构建和关键流程验证。
- Apple 签名、iCloud 配置、分发容器与 CLI 读权限验证。
- 对比 P1 冷启动、P2 本地保存与 CLI 查询基线；不得未经说明出现超阈回退。
- 无障碍、手势、最小窗口、离线与恢复/升级验证。
- Release 说明与版本号、tag、构建产物一致。

未完成项必须列为已知限制或阻止发布，不得把模拟器、单元测试或浏览器原型证据冒充真机验证。

### 紧急修复

仅对已发布版本使用 hotfix：

1. 从最新正式 tag 创建临时 `hotfix/<issue>-<desc>`。
2. 最小范围修复并通过必要验证，向 `main` 提交 PR。
3. 合并后从 `main` 的新提交打 PATCH tag 并创建 Release。
4. 视情况把修复合回仍在支持的旧版本基线；删除 hotfix 分支。
5. 事后补齐事故说明、回归测试和发布记录。

## 6. Agent 决策表

| 请求或场景 | 默认处理 |
| --- | --- |
| 新增功能/页面 | 从 `main` 创建 `feat/Px-<topic>`，完成实现、验收更新和 PR |
| 修 bug | 创建 `fix/Px-<topic>`，补复现与回归测试，提交 PR |
| 仅改文档/设计评审 | 创建 `docs/<topic>` 或 `design/<topic>`，仍走 PR 和评审 |
| 性能/测试 | 创建 `test/Px-<topic>`，记录设备、数据、命令、基线与结果 |
| CI/发布准备 | 创建 `chore/ci-<topic>`，说明 required checks 和版本影响 |
| 整理很多分支 | 先列分支与 PR；保留有未合并工作的分支，已合并/关闭后删除 |
| 发版 | 核对阶段范围与 P7、提出版本建议；经人工批准后打 tag 并创建 Release |
| 产品口径不清 | 先询问或创建 Draft PR，不自行扩大范围 |

## 7. 参考来源

以下资料是规约依据，链接用于复核，不代表本项目已完成相应验证：

- GitHub Docs — [GitHub flow](https://docs.github.com/en/get-started/using-github/github-flow)：创建描述性分支、小步提交、PR 评审、检查、合并、删除分支。
- Git Book — [Branching Workflows](https://git-scm.com/book/en/v2/Git-Branching-Branching-Workflows)：长期分支与主题分支是常见 Git 工作流。
- Conventional Commits — [Specification 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/)：提交结构、`feat`/`fix` 与 SemVer 的对应关系。
- Semantic Versioning — [SemVer 2.0.0](https://semver.org/)：MAJOR/MINOR/PATCH 与预发布版本号。
- GitHub Docs — [About releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)：Release 基于 Git tag，支持发布说明和产物。
- GitHub Docs — [About protected branches](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches)：PR 评审、状态检查、会话解决、线性历史等保护设置。
- 本项目人工设置清单：[.github/BRANCH_PROTECTION.md](.github/BRANCH_PROTECTION.md)。

### Mac 发布架构

后续 macOS 发布仅支持 Apple Silicon（`aarch64-apple-darwin`）。发布前须检查安装包和更新包架构，并验证已安装版本的在线更新路径。现有通用包构建脚本尚待调整，历史版本不受影响。
