# SuperLink 第十三轮发布冻结验收

2026-12-19，结论为 **暂缓正式发布（NO-GO）**。当前阶段仅处理发布阻断与复验。工作区基于 v0.2.16（15638d8b7f27e4a42b4ffcd965e152f5b81c2198），含未提交改动。未创建新提交、标签或正式候选版本。历史记录与本机同版本号的调试产物分别核验，不能相互替代。

## 平台结果

| 环境 | 已取得的证据 | 未完成 |
| --- | --- | --- |
| macOS ARM64 | 实机隔离安装、启动、失败回退、升级、重启和数据库检查通过 | 新冻结版本的正式签名、公证、系统信任及原生复验 |
| macOS Intel | 本机交叉构建 x86_64 应用、助手和驱动，Rosetta 下完成同一套操作 | Intel 实机原生验证及正式信任检查 |
| Windows x64 | 已发布安装器解包后与 ZIP 的 184 个应用文件逐项同名、同 SHA-256。当前代码核心库目标检查通过 | 新版本原生构建、签名、安装、注册表、升级、回退与卸载 |
| Windows ARM64 | 已发布安装器与 ZIP 同样为 184/184 一致。当前代码核心库目标检查通过 | 同上，需 ARM64 原生 Windows |

macOS 两个架构分别使用真实 v0.2.15 旧包，目标分别为已发布 v0.2.16 和本地调试构建。测试校验 DMG、只读挂载、复制到含中文及空格的临时目录、首帧握手，破坏暂存入口后核对回退二进制并重启，再正常升级。验证旧工作区已提交的 WAL 数据、未提交记录、状态快照、外键与 SQLite 完整性。旧助手初测未将隔离工作区传给子进程，显式传递 SUPERLINK_DATA_ROOT 后复测通过。

后续加强了安装目录反向比对与回退全文件核验。再次运行时桌面已锁定，历史 ARM64 应用进入事件循环后 60 秒内未确认首帧。已增加锁屏检查，不跳过握手。加严后的四份 DMG 与 ZIP 双向比对、额外文件拒绝均通过。完整新版回退校验仍需在解锁的图形会话复跑。

Windows 两个 MSVC 目标仅对 superlink-update、superlink-update-helper、superlink-infra、superlink-domain、superlink-sql 运行 cargo check --all-targets，未链接或运行 Windows 桌面程序。本机新增 x86_64-apple-darwin 和 aarch64-pc-windows-msvc Rust 目标。

## 历史制品与签名

- [应用 v0.2.16](https://github.com/ealink1/super-link/releases/tag/v0.2.16) 的 24 项和[驱动 v0.2.16](https://github.com/ealink1/SuperLink-DriverAgents/releases/tag/v0.2.16) 的 150 项远程文件名、大小及 SHA-256 与预期集合完全一致，含两份按仓库分别重建的 SHA256SUMS.txt。应用清单的 23 项在本地逐项校验通过。
- 独立配置的发布公钥验证 v0.2.15 和 v0.2.16 更新清单通过。新增 Rust 校验器复核 v0.2.16 签名及 151 条记录，包含 4 个应用 ZIP 与 147 个驱动。每个平台的多种驱动名称共享相同二进制，实际每平台下载一份驱动，按相同摘要建立临时硬链接，所有驱动条目分别核对远端摘要和大小。未对 147 份远端文件逐份下载。
- 当前 macOS 两份调试包各完成 37 次驱动类型、协议、实现及制品检查。该检查不涉及数据库连接。历史四平台驱动数量依次为 37、37、37、36，Windows ARM64 不含 DuckDB。
- 历史两份 macOS 应用均为临时签名，未设 TeamIdentifier。两份 DMG 未签名。四项均无随包公证票据。两份本地调试包均被 Developer ID 正式检查拒绝。历史 Windows 两份安装器及各自的主程序、更新助手、内置 SQLite 共八个 PE 的嵌入式证书表长度均为零。更新清单验签通过不能证明操作系统信任这些安装包。

## 冻结后的发布条件

1. 使用新的不可变发布提交和高于迁移基线 v0.2.16 的版本。正式模式校验基线 ZIP 固定摘要，模拟旧版标记仅供非正式演练。基线更新时要同步复核四份已签清单中的摘要。
2. 为原生构建环境配置受控签名身份。macOS 需要开发者证书、对应私钥和钥匙串公证配置，变量为 SUPERLINK_MAC_SIGN_IDENTITY 与 SUPERLINK_MAC_NOTARY_PROFILE。Windows 需要可用的证书及私钥、SUPERLINK_WINDOWS_CERT_SHA1 与 SUPERLINK_WINDOWS_TIMESTAMP_URL。工作流变量仅选择已有身份，当前未配备证书导入或远程签名服务。参考 [Apple 公证流程](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) 与 [Microsoft SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)。
3. 在四个原生图形环境分别完成安装、旧版启动、异常回退、正常升级和数据校验。Windows 仅在一次性 GitHub 托管执行器上运行安装器，校验卸载注册及卸载文件。macOS 正式验收拒绝 Rosetta。工作流尚未远端执行。
4. 各平台验收记录绑定源码、版本、基线、构建信息、文件清单、ZIP 和安装器。记录是受信任工作流内的 JSON，不提供独立密码学证明。合并时拒绝缺失平台和重名文件，公开前使用客户端验签逻辑重新验证清单与制品。实测公开流程仍缺四份正式记录。
5. 同一冻结构建需要完成长稳时长。此前的 RC2 后台任务继续运行，采样至 2,520 秒时为 29,353 循环。开发版重启造成桌面 PID 分段，不能折算为冻结版连续运行时间。

## 本地回归

Rust 工具、更新库和更新助手 104 项通过，相关 Clippy 通过。发布冻结 6 项及 RC 制品 3 项 Python 测试通过。工作流 actionlint、矩阵校验、架构与上游检查通过。未向公证服务上传、未触发远端工作流或发布，未覆盖已安装应用。

```sh
python3 tools/test_freeze.py
python3 tools/test_rc_release.py
actionlint .github/workflows/ci.yml .github/workflows/release.yml
cargo test --locked --manifest-path rust/Cargo.toml -p superlink-tools -p superlink-update -p superlink-update-helper
```
