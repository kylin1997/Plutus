# Plutus

Plutus 供一个人盘点家庭资产与负债。第一阶段支持建账、核对余额、查看持仓和维护固定开支。智能投资分析和家庭财务计划分两期后续开发。

应用使用 Tauri 2、React 和 Rust。Mac 使用侧栏和账户分栏，iPhone 使用底栏和单账户详情。两端都先把余额和变动历史写入本机 SQLite。架构和 Apple 平台验证事项见 [Tauri 2 技术设计](docs/Plutus-技术设计-Tauri2.md)。

## 在 Mac 上安装本机版

需要 macOS 14 或更新版本。v0.4.0 及此前的通用安装包包含 Apple Silicon 和 Intel。后续发布仅面向 Apple Silicon。现有打包脚本仍生成通用包，须调整并验证后才能按新规发布。测试包使用临时签名，未经过 Apple 公证。

1. 在 [Mac 构建记录](https://github.com/kylin1997/Plutus/actions/workflows/mac-package.yml)中打开成功的运行，下载并解压 `Plutus-Mac-universal`。
2. 在解压目录运行 `shasum -a 256 -c Plutus-*-universal.dmg.sha256`。确认结果为 `OK`。
3. 打开 DMG，把 Plutus 拖到“应用程序”。首次打开后，从**添加账户**开始建账。
4. 如果 macOS 阻止打开，先核对来源和校验和。确认可信后，在**系统设置**的**隐私与安全性**中为 Plutus 选择**仍要打开**。

本机版不连接 iCloud。先用虚构数据试用。真实同步需要签名、CloudKit 容器和同一 Apple 账户下的设备验证。

## 在 Mac 内更新

用带在线更新的安装包覆盖旧版一次。安装到“应用程序”后，可在**设置 → 软件更新**查看版本和手动检查。支持在线更新的版本也会在每天首次打开时检查。发现新版后，先选择**下载更新**，然后选择**安装并重启**。下载期间可以继续查看和编辑账本。

更新会替换 `Plutus.app` 及其中的只读 CLI。账本和应用配置保存在当前数据目录。若提示应用所在位置无法写入，将 Plutus 移到自己可以写入的应用程序文件夹后再试。

### 生成在线更新候选

正式安装包通过 GitHub Releases 提供更新。由仓库维护者保管 Tauri 更新签名私钥，使用 GitHub Actions 的 `plutus-release` 环境配置 `PLUTUS_UPDATER_PUBKEY` 变量、`TAURI_SIGNING_PRIVATE_KEY` 密钥和对应的密码密钥 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。正式版和后续发布使用同一对密钥。私钥丢失后，已安装客户端无法验证用新密钥签名的更新。

在版本标签上运行 **Plutus Mac release candidate**。现有脚本生成双架构 DMG、校验和、应用更新归档、签名和 `latest.json`。后续发布须先将脚本调整为仅生成 Apple Silicon 包，并验证旧版本在线更新兼容性。确认产物后，在同一标签的 GitHub Release 中一起上传并发布。PR 的更新测试使用临时密钥和本机服务器，测试包只用于自动验收。

## 读取或备份账本

Mac 默认在 `~/Library/Application Support/com.plutus.ledger` 保存账本和配置。在**设置 → 数据**中可选择空文件夹或恢复默认。Plutus 校验并启用新目录后会删除原账本和配置，并在原目录清空时一并删除目录。其他文件会保留。应用是唯一写入者。请将备份与正在使用的账本分开存放。

首次打开应用后，agent 可以通过只读 CLI 查询本机账本。CLI 默认跟随应用当前目录，`--database PATH` 可读取指定账本。金额字段以分为单位。界面上的金额遮罩不会隐藏命令输出。

```sh
cli=/Applications/Plutus.app/Contents/Helpers/plutus
"$cli" summary --json
"$cli" accounts --json
"$cli" history --json
"$cli" expenses --year 2026 --json
```

本机版请查看默认的 `working` 视图。未上传的操作计入 `pending_count`。`confirmed` 只包含云端已确认的数据。

在**设置 → 数据**中导出 JSON 备份或 CSV 摘要。文件包含真实金额，请妥善保存。恢复账本时选择 JSON，核对预览后再确认。已有记录默认跳过。恢复到新账户的旧历史保留在导入设备。CSV 仅包含当前账户摘要，不能用来恢复持仓和定期明细。

## 运行校验与构建

安装 Node 24、稳定版 Rust 和 Xcode 后，在 Mac 上运行以下命令。

```sh
npm ci
npx playwright install chromium
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash scripts/package-mac.sh
```

脚本先运行 [plutus-verify](skills/plutus-verify/SKILL.md)，通过后才生成 `release/` 下的 DMG 和校验和。单独校验用 `bash skills/plutus-verify/verify.sh`。本机开发用 `npm run tauri -- dev`。开发版也使用同一账本目录，请先备份。

### 验证 Apple 平台

在 Mac 上运行 `npm run tauri -- ios init --ci` 生成本地 Xcode 工程。用 `npm run tauri -- ios dev` 启动模拟器。模拟器编译和浏览器窄屏检查不覆盖 iPhone 真机的键盘、VoiceOver 和同步体验。

自动同步使用 `cloudkit` 功能开关和 [CloudKit 权限清单](ledger/apple/Plutus.entitlements)。签名团队须能使用 `com.plutus.ledger` 和 `iCloud.com.plutus.ledger`。为签名构建配置匹配的描述文件、iCloud 权限和容器环境。开发容器中的私有区域 `PlutusLedger` 保存 `PlutusHead` 和 `PlutusChange`。生产环境需先部署对应记录类型。应用在保存后、回到前台、恢复网络和前台定时检查时同步。同一账户存在两个版本时，在**设置 → 数据**核对并选择。

## 先看设计截图

![iPhone：总览、五步建账、投资](docs/design/iphone-core.png)

![iPhone：规划、现金流、保单](docs/design/iphone-planning.png)

![Mac 总览](docs/design/29-overview.png)

![Mac 资产分栏](docs/design/11-mac-assets.png)

[储蓄卡明细](docs/design/24-iphone-savings.png) · [投资管理](docs/design/21-mac-investment.png) · [黄金持仓](docs/design/23-iphone-gold.png) · [全部截图](docs/design/README.md)

## 交互与需求

[添加账户](docs/design/README.md#添加账户)时，先选现金与存款、投资、固定资产、应收或负债，再选[账户类型](docs/Plutus-需求草案.md#4-建账与余额)。

账户可按银行或机构汇总，按需核对并保留更正历史。储蓄卡可维护活期和多笔定期，支持提前和部分支取。投资账户可选简易或明细模式。[投资管理](docs/Plutus-需求草案.md#5-投资口径)可查看股票、基金、黄金等持仓的成本、市值和盈亏。

Mac 评审可直接查看[最新总览截图](docs/design/29-overview.png)和[固定开支明细](docs/design/30-expenses.png)，也可下载 [Mac 交互原型](docs/Plutus-Mac现状分析原型.html)后在浏览器打开。原型默认显示总览，侧栏可进入现状分析。

[单文件交互原型 v3](docs/Plutus-交互线框.html)保留 iPhone 与 Mac 的早期设计供对照。原型使用虚构数据，刷新后重置。

1. [产品需求与阶段范围](docs/Plutus-需求草案.md)和[功能验收](docs/Plutus-功能与验收.md)
2. [双平台界面与手势](docs/Plutus-界面设计方案.md)
3. [同步设计](docs/Plutus-同步与冲突.md)与[数据模型](docs/Plutus-数据模型.md)
4. [开放格式](docs/Plutus-开放数据格式.md)、[CLI](docs/Plutus-CLI接口.md)、[SQLite schema](docs/Plutus-schema.sql)
5. [开发计划与进度](docs/Plutus-开发计划.md)

界面方向已由用户确认（2026-12-01）。

Mac 总览先展示净资产、总资产和总负债，再并排显示资产构成与负债构成。固定开支仅在当年生效，按月付、年付分别汇总，总览显示当月月付、本年年付和全年预计。点击「查看明细」或按 ⌘4 进入「固定开支」，可新增、编辑或删除项目。[Mac 评审回归](docs/Plutus-功能与验收.md#mac-评审回归)

## 贡献与发布

`main` 是唯一主干和可发布基线；开发按 P1–P7 阶段拆成短期分支与 PR，版本采用 SemVer 2.0.0。贡献、迭代、评审和发布规则见 [CONTRIBUTING.md](CONTRIBUTING.md)；agent 工作入口见 [AGENTS.md](AGENTS.md)；GitHub 侧保护设置见 [分支保护清单](.github/BRANCH_PROTECTION.md)。
