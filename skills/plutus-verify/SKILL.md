---
name: plutus-verify
description: Validate the Plutus phase-one household ledger and Mac release candidate before packaging. Use after changes to the React app, Rust ledger, CLI, sync bridge or release steps.
---

# Plutus 验收

从项目根目录运行。使用 Node 24、稳定版 Rust 和干净的临时账本。执行 Pstack 的行为验证与分步验收，对每个候选提交重新检查，保留失败步骤的原始输出。

1. 运行 `npm ci` 和 `npx playwright install chromium`。已有系统 Chromium 的环境可指定 `CHROMIUM_PATH`。
2. 运行 `bash skills/plutus-verify/verify.sh`。检查 SQLite 重启、操作去重、冲突选择、批量回滚、持仓、定期、固定开支独立入口、分段调价、周期切换、全年预计与 CLI 对账、导入预检与恢复、金额隐藏、只读 CLI 和生产前端。浏览器通过测试适配器调用 Rust 实际读写，在独立进程重新读取同一临时数据库。验证设置中的目录迁移、更换失败时保留账本、成功后删除原目录、恢复默认以及 CLI 跟随当前目录。检查 15 种账户、五种定期结算、已删除开支恢复以及 900 × 640 下的键盘和筛选操作。可在安装 Playwright WebKit 后运行 `PLUTUS_WEBKIT=1 node skills/plutus-verify/browser.mjs` 复验。记录 macOS 编译、模拟同步和真机同步各自的结果。
3. 任一检查失败时，先保留复现输入并修复，重新执行整个受影响阶段。在 macOS 15 或更新系统上运行 `bash scripts/package-mac.sh` 会再次执行校验，再构建双架构应用和 CLI。核对磁盘映像、代码签名、两种架构、挂载复制、应用启动、CLI 和校验和。产物位于 release/。
4. 本地版使用临时签名和本机账本。验证 iCloud 需签名配置、授权设备与同一 Apple 账户。在 Mac 和 iPhone 离线分别修改同一个账户，联网后检查候选值与时间、另一独立账户的同步和解决后双端及 CLI 一致。记录设备型号、系统、构建和实测结果。设备不可用时标为未验证。
5. 修改软件更新后，在浏览器检查每天首次启动、手动检查、下载进度、稍后处理和显式安装。在 macOS 的在线更新任务中确认旧应用读取测试发布源、拒绝篡改包、安装签名新版并重新启动，升级后 CLI 仍能读取自定义数据目录。生产候选另核对发布标签、版本、公钥和归档所含 CLI。
