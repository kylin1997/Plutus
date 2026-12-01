# Plutus

Plutus 是面向 iPhone 与 Mac 的个人家庭资产助手。首版记录账户余额、资产负债和变化历史；同一 Apple 账户通过 iCloud 自动同步。离线可查看，修改需要联网。Mac 上计划提供只读 CLI，供 agent 查询本机已同步的数据。

## 当前进度

目前是产品与技术设计阶段。仓库包含需求、交互线框、数据模型和 SQLite 建表草案；尚无可运行的 iOS/macOS 应用，也未完成 CloudKit 真机验证。线框使用演示数据。

## Review 顺序

1. [开发计划](Plutus-开发计划.md)与[需求草案](Plutus-需求草案.md)
2. [iPhone / Mac 交互线框](Plutus-交互线框.html)与[界面方案](Plutus-界面设计方案.md)
3. [同步与版本校验](Plutus-同步与冲突.md)及[数据模型](Plutus-数据模型.md)
4. [SQLite 建表草案](Plutus-schema.sql)、[开放数据格式](Plutus-开放数据格式.md)和[CLI 接口](Plutus-CLI接口.md)

线框是单文件 HTML。下载后用浏览器打开，点击顶部按钮可切换总览、账户、分析、历史和版本过期状态。按钮仅演示页面流程，不连接真实财务数据。
