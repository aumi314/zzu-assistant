# 第三方源码副本：libzzu

本目录是 **上游源码的只读副本（vendored snapshot）**，不是本项目的代码，也不参与构建。

| 项目 | 值 |
| --- | --- |
| 上游仓库 | <https://github.com/Illustar0/libzzu> |
| 快照提交 | `2f9428b4dc320ddc2cea06fe36c25aee6c0c219d` |
| 提交日期 | 2026-12-08T23:52:27+08:00 |
| 最近标签 | `v0.8.1` |
| 许可证 | MIT OR Apache-2.0（见本目录 `LICENSE-MIT`、`LICENSE-APACHE`） |
| 引入日期 | 2026-12-11 |
| 引入方式 | `robocopy` 复制工作区，**已剔除 `.git/` 与 `target/`** |

## 为什么放在这里

`libzzu` 是郑州大学各系统（统一身份认证 CAS、本科教务 EAS、校园卡与电控、校园邮箱、校园网 Portal）的异步 Rust 客户端，带 C ABI。`zzu-assistant` 的协议实现是**按它的规格自己写的**，没有代码级依赖；把源码放进仓库只为三件事：

1. **协议规格可追溯**：`crates/campus`（Portal 探测 / XOR / 运营商 / 下线 / 自助服务）与 `crates/zzu-cas`（CAS、ecard、eas）里的字段名、端点、参数，都能在这里找到出处。
2. **后续迭代有参照**：空教室分页、培养方案、邮箱、图书馆 SSO 跳转等尚未实现的部分，直接对照 `crates/zzu/src/`。
3. **离线可查**：不需要联网 clone 就能核对上游行为。

整理后的中文规格笔记在 [`../../docs/teishucan-libzzu-study.md`](../../docs/teishucan-libzzu-study.md)。

## 边界（重要）

- **不要**把本目录加入 `Cargo.toml` 的 `members`。根工作区已用 `exclude = ["third_party"]` 排除，`cargo metadata` 里不会出现 `zzu` / `libzzu` 两个 crate。
- **不要**在本目录里改代码。需要修改时改上游并发 PR，或在本项目自己的 crate 里重写。
- **不要**在这里跑 `cargo build` / `cargo test`：它有自己的 `rust-toolchain.toml`、`.NET` 构建脚本和 `reqwest 0.13` 等依赖，会污染本仓库的 `target/` 与锁文件。
- 上游 `.github/`、`.fallout/`、`build/`（C# 构建脚本）都是原样保留的死文件，GitHub 只认仓库根目录的 `.github`，嵌套的不会触发任何 CI。

## 如何更新快照

```sh
git clone --depth 1 https://github.com/Illustar0/libzzu /tmp/libzzu
rm -rf /tmp/libzzu/.git /tmp/libzzu/target
robocopy /tmp/libzzu third_party/libzzu /MIR /XD .git target
```

更新后同步改本文件顶部的提交哈希、日期与标签。
