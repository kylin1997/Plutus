# Plutus Agent 工作规约

本文件是 agent 在本仓库工作的入口。开始任何修改前，按以下顺序读取：

1. [README.md](README.md)
2. [CONTRIBUTING.md](CONTRIBUTING.md)
3. [Plutus-开发计划.md](docs/Plutus-开发计划.md)
4. 当前任务涉及的需求、设计或验收文档（优先 [Plutus-功能与验收.md](docs/Plutus-功能与验收.md)）
5. [.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md)

如用户指令与本规约冲突，以用户明确指令为准，并在 PR 或交付说明中记录例外。

## 强制规则

- 后续 macOS 发布仅面向 Apple Silicon（arm64 / aarch64-apple-darwin）。新发布的安装包、在线更新包和发布验收以该架构为目标，不再将 Intel 或通用二进制作为发布要求。已有版本和历史产物保持原状。更改发布脚本时，须同步核对已安装版本的在线更新兼容性。

- `main` 是唯一默认主干和可发布基线。不得直接向 `main` commit 或 push；不得 force-push、删除或重写 `main`。
- 每个独立工作项从其更新的最新 `main` 创建一条短期分支；一个 PR 只解决一组相关变更。不要新建长期 `develop`、`release/*` 或 `hotfix/*` 分支，发布冻结和 hotfix 仅按 [CONTRIBUTING.md](CONTRIBUTING.md#5-发版规范)临时创建。
- 提交信息必须符合 Conventional Commits：`type(scope): description`。中文描述可用，但 `type`、可选 `scope`、冒号和空格结构必须保留。
- 不确定是否需要评审、尚未达到验收标准或包含产品口径变化时，创建 Draft PR，不要静默合并或跳过评审。
- 涉及产品需求、功能验收、数据模型、同步口径、CLI 或架构的变更，必须同步更新对应 Markdown 文档，不能只改原型或代码。
- PR 描述必须引用可追溯的验收编号（见 [Plutus-功能与验收.md](docs/Plutus-功能与验收.md)）；P1–P7 工作项按 [Plutus-开发计划.md](docs/Plutus-开发计划.md)记录测试环境、命令、基线与结果。
- 不得编造 issue/PR 编号、版本号、测试结果、设备验证或发布状态。尚未实现或未验证的事项保持待办状态。
- 不添加长期并行开发分支体系，不删除现有 `review/product-design-v1`，不修改 GitHub 远端设置或远端分支，除非用户明确授权。
- PR 合并或关闭后，建议删除本地与远端源分支；只保留 `main` 和经维护者明确批准的长期评审分支。

## 接到任务时的执行顺序

1. 运行 `git fetch --prune`，查看 `git status -sb`、`git branch -a -vv` 和相关 PR，确认工作是否已存在。
2. 确定任务对应的 P1–P7 阶段、验收编号与目标文档；有歧义时先询问，不要自行扩大范围。
3. 从最新 `main` 创建符合命名规则的分支，实现、测试并同步文档。
4. 自检：变更单一、提交信息合规、验收证据完整、无敏感数据、无未解释的行为变化。
5. 按 PR 模板提交 Draft 或正式 PR；等待至少 1 名维护者批准和所需检查通过。
6. 合并后更新 `Plutus-开发计划.md` 的对应勾选状态，并清理已完成的源分支。

## 常见任务映射

| 用户请求 | 默认分支 | 必须动作 |
| --- | --- | --- |
| 新增功能或页面 | `feat/Px-<topic>` | PR、验收编号、双平台影响说明 |
| 修复缺陷 | `fix/Px-<topic>` | PR、回归测试、复现与验证证据 |
| 文档或设计评审 | `docs/<topic>` 或 `design/<topic>` | PR、同步相关结论与验收文档 |
| 性能或测试 | `test/Px-<topic>` | PR、设备/数据/命令、基线与对比 |
| CI 或发布准备 | `chore/ci-<topic>` | PR、说明对 required checks 的影响 |
| 整理很多分支 | 不新建分支 | 先列分支与对应 PR；保留有未合并工作的分支，合并/关闭后删除 |
| 发版 | `main` 候选提交；必要时临时 `release/*` | 核对阶段范围与 P7 清单、提出版本建议，经人工批准后再打 tag 和创建 Release |

分支命名格式为 `<type>/<P编号或主题>-<kebab-case>`，示例见 [CONTRIBUTING.md](CONTRIBUTING.md#1-分支模型)。所有标签必须遵循 SemVer 2.0.0，发布 tag 一经推送不得移动或删除。

## 参考依据

分支流程采用 GitHub Flow 与 Git 的长期主干/短期主题分支共识；提交采用 Conventional Commits 1.0.0；版本采用 SemVer 2.0.0；发布采用 GitHub Releases；主干约束采用 GitHub protected branches。完整链接见 [CONTRIBUTING.md](CONTRIBUTING.md#7-参考来源)。
