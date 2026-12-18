---
name: plutus-loan-verify
description: 在调整 Plutus Rust 贷款、调息、缩期或舍入逻辑时验证 L02 和 L03。
---

# 贷款计算验收

从项目根目录执行，使用稳定 Rust 和 Python 3.9 以上。所有样本均为虚构数据，脚本不会打开用户账本。

1. 执行 `cargo test --locked --manifest-path ledger/Cargo.toml --test loan`。核对 L02 的两种 194 期结果和 L03 的日期、重复提前还款、费用及错参。修改计算时先添加会失败的行为用例。
2. 执行 `python3 skills/plutus-loan-verify/check.py`。该脚本调用编译后的 Rust 示例，对照独立的 Decimal 参考算法。随机种子 71，400 组本金、期限及利率分别测试三类贷款。逐组比较首期金额、总利息、实际期数和尾期金额。失败时保留输入、两份结果并复查半分边界。
3. 执行 `cargo fmt --manifest-path ledger/Cargo.toml --check` 和 `cargo clippy --locked --manifest-path ledger/Cargo.toml --all-targets --features cloudkit`。与基线比较。最后按 [plutus-verify](../plutus-verify/SKILL.md) 做项目回归。

验收记录区分纯计算、应用、CLI 和设备。测试未覆盖的层级不得标为已通过。

## 应用、账本和同步验证

- 运行 `cargo test --locked --manifest-path ledger/Cargo.toml --features cloudkit`。检查 loan_store、cli 和 sync 测试。使用临时库验证贷款与银行卡同时成功或同时回滚、手工替换生效月、纠正、结清、备份恢复与冲突后重试。
- 运行 `bash skills/plutus-verify/verify.sh`，如需指定浏览器则设置 CHROMIUM_PATH。设置 PLUTUS_LOAN_IMAGES 到临时目录可保存六张贷款流程截图。浏览器测试调用本机 Rust 测试桥。核对试算前后快照、四笔独立贷款、CLI 缩期、存单不变、银行卡补核对、关联月供、调息及纠正误结清。
- 执行 `cargo clippy --locked --manifest-path ledger/Cargo.toml --all-targets --features cloudkit -- -D warnings`。签名设备另按 L07、L08 做网络中断、共享还款卡、重启和版本隔离验证。参见[应用验证](../../docs/Plutus-贷款应用验证.md)。
