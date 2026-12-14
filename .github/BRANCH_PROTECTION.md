# main 分支保护设置

分支保护属于 GitHub 仓库设置，不能仅靠仓库内文件可靠声明。本文件记录应由维护者人工完成的配置，并在每次仓库权限或 CI 变更时复核。设置依据见 [CONTRIBUTING.md](../CONTRIBUTING.md)。

## 目标配置

对 `main` 启用分支保护规则：

- 禁止直接 push；所有变更通过 PR 进入。
- 禁止 force push。
- 禁止删除分支。
- 要求至少 1 名维护者批准。
- 新提交推送后取消过期批准（dismiss stale approvals）。
- 要求所有对话解决后再合并。
- 要求分支在合并前为最新（Require branches to be up to date）。
- 要求状态检查：`docs-check`、`commit-check`。Tauri 工程稳定且 `build-check` 真正执行构建后，将其加入 required checks。
- 建议要求线性提交历史；如大型设计评审需要 merge commit，由维护者明确批准并在 PR 说明。
- 是否让管理员同样受规则约束：单人/小团队可自行决定，但必须在这里记录决定；推荐开启，避免绕过评审。
- 不启用“锁分支”，除非进入正式发布冻结且维护者明确决定。

## GitHub Web 操作步骤

1. 打开仓库 `Settings` → `Branches` → `Add branch ruleset` 或 `Add branch protection rule`。
2. 目标分支填写 `main`。
3. 按“目标配置”勾选保护项，并在 required status checks 中选择 `docs-check`、`commit-check`。
4. 保存后创建一条测试 PR：验证无批准不能合并、检查失败不能合并、直接 push `main` 被拒绝。
5. 在仓库 `Settings` → `Actions` → `General` 确认 Actions 允许运行；PR 来自 fork 时保持只读 token 权限。
6. 复核频率：每次 CI job 名或权限变更后一次；其它至少每季度一次。

## GitHub CLI 示例

以下示例仅作为记录，执行前需确认组织中是否允许 ruleset/protection API 写入，并由维护者人工批准：

```bash
gh api repos/kylin1997/Plutus/branches/main/protection \
  --method PUT \
  --field required_status_checks.strict=true \
  --field required_status_checks.contexts[]=docs-check \
  --field required_status_checks.contexts[]=commit-check \
  --field enforce_admins=true \
  --field required_pull_request_reviews.required_approving_review_count=1 \
  --field required_pull_request_reviews.dismiss_stale_reviews=true \
  --field restrictions=null \
  --field allow_force_pushes=false \
  --field allow_deletions=false
```

如果仓库启用了 rulesets，优先在 Web UI 配置 ruleset；同一分支不要叠加多个互相冲突的 protection 规则。

## 复核清单

- [ ] `main` 已启用保护且无法直接 push
- [ ] 至少 1 名维护者批准
- [ ] `docs-check` 与 `commit-check` 为 required checks
- [ ] 对话解决与最新分支要求已启用
- [ ] force push 与删除被禁止
- [ ] 管理员是否受约束已明确记录
- [ ] 测试 PR 已验证保护规则生效
