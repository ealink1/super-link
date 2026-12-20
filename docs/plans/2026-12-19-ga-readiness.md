# SuperLink 第十四轮 GA 准入报告

2026-12-19，结论为 **暂缓发布（NO-GO）**。当前工作区基于 v0.2.16，包含未提交修改。本地 Release 构建用于复验，未创建新标签、修改历史记录、上传公证材料、发布制品或替换系统安装版。

## 已执行的检查

| 项目 | 结果 |
| --- | --- |
| 签名环境 | 本机 security find-identity 报告 0 个有效代码签名身份。notarytool 1.1.4、stapler 可用。没有为本次任务配置公证 profile，未验证 Apple 账号访问，也未进行公证提交。 |
| 远端环境 | 只读核对仓库配置名称。已有更新清单公私钥及驱动仓库访问配置。未发现系统签名变量、专用 GA 执行器配置或已注册的仓库自托管执行器。未运行远端工作流。 |
| macOS ARM64 | 本机用 Cargo release 配置和已有更新公钥构建应用、助手与驱动，生成临时签名的 ZIP、DMG。已验证安装内容双向一致、独立工作区启动、真实 v0.2.15 旧版首次打开、破坏暂存入口后的全文件回退、旧版重启、正常升级、重启、WAL 和数据库完整性。内置及独立驱动类型、协议、元数据共 37 项通过。正式签名检查按预期拒绝本机包。 |
| macOS Intel | 经 Rosetta 运行 v0.2.15 到 v0.2.16 的已发布包，通过分离工作区后的完整安装、回退和升级流程。仍缺新版本 Intel 实机结果。 |
| Windows x64 和 ARM64 | 从历史发布获取旧安装器，核对固定 SHA-256，大小分别为 44,455,627 和 37,543,231 字节。未执行 PE 文件、Windows 签名或原生安装流程。 |
| 回归 | Rust 发布与更新相关 104 项、事务负载 3 项通过。发布工作流的 Rust 子集另跑 77 项，与前述用例有交集。Python GA 13 项、冻结 6 项、RC 3 项通过。Clippy、actionlint、矩阵、架构、资源和上游检查通过。 |

两份 v0.2.15 基线 ZIP 使用仓库配置的更新公钥验签后逐一核对摘要。新 GA 工作流的固定基线为 v0.2.16，正式版本须高于它，且不得带预发布后缀。本地测试版本号与历史版本相同，二进制不同。

## 长稳与发布判定

- 原 RC2 后台负载保留。采样至 8,850 秒时累计 99,457 次循环，开发版重启按进程分段。不能用该数据证明新版本连续运行。
- 首轮 90 秒短测完成 1,039 次事务循环。将同一日志交给 GA 检查时，因时长不足被拒绝。
- 新的 8 小时独立测试于本机时间 14:57:54 启动，桌面 PID 28347，事务负载 PID 28360，日志位于 `/tmp/superlink-ga-rsmv4ir7/ga-soak.jsonl`。采样与运行结果以该日志为准。退出时移除本次临时 ZIP。勿关闭该隔离窗口。
- 本机优化包 SHA-256 为 `ddf4d77afa3025e02dfce960b52c7bf80b556e2433d1001fe289453a891df02c`。桌面从该 ZIP 解出，事务负载由独立的 Rust 测试进程通过包内 SQLite 驱动执行。测试覆盖桌面存活与资源、事务和驱动稳定性，不包含持续鼠标或键盘交互。
- 正式工作流用同一次构建的 macOS ARM64 ZIP 运行 8 小时。发布前重新核对版本、提交、ZIP 摘要、桌面 PID、心跳、事务进度、进程退出及首尾窗口资源变化。沿用 P0 的中位数增量阈值，RSS 16 MiB、文件描述符 2、线程 3、子进程 0。中断、超限、缺失记录或候选更换均不放行。长稳只在 ARM64 macOS 运行，四个平台另行要求原生验收。
- JSONL 及各平台验收记录依赖受控工作流的制品传递，不作为独立的数字签名。此次本地包的运行结果不能复用于后续正式签名包。

## 正式环境配置与阻断项

1. 在受控的 macOS 执行环境中预置 Developer ID Application 证书及私钥，通过 SUPERLINK_MAC_SIGN_IDENTITY 指定精确名称或指纹。通过 SUPERLINK_MAC_NOTARY_PROFILE 指向钥匙串中的公证凭据。预检只查询公证历史。正式构建分别提交独立驱动、应用和 DMG，要求 Apple 返回 Accepted，并对应用和 DMG 装订及验证票据。
2. Windows 使用当前用户的证书存储区和 Windows SDK SignTool。SUPERLINK_WINDOWS_CERT_SHA1 选择具有可用私钥的代码签名证书，SUPERLINK_WINDOWS_TIMESTAMP_URL 指定 HTTPS 时间戳服务。验证发行者与时间戳。仅在一次性 GitHub 托管的 Windows 环境中运行安装器，分别检查干净安装和真实旧安装器升级、回退、注册表版本、卸载残留。
3. SUPERLINK_SIGNING_RUNNERS 可按 darwin-amd64、darwin-arm64、windows-amd64、windows-arm64 设置 JSON 格式的预配执行器标签映射。未配置的项目使用原矩阵标签，缺少身份时预检失败。该配置不会导入证书或创建密钥。
4. SUPERLINK_GA_RUNNER 指定独立、可持续运行 8 小时且具有原生 ARM64 macOS 图形会话的受控执行器。工作流给该任务预留 600 分钟，包含构建与校验时间。没有可用执行环境时，正式流程阻断。草稿和预热流程不会由本工作流启用系统签名与公证。
5. 在不可变的新提交及新版本上取得真实签名、公证、四平台原生验收记录和同一正式包的完整长稳结果后再评估 GA。本轮未取得这些证据。

## 本地复验入口

```sh
python3 tools/ga_signing.py
python3 tools/test_ga.py
python3 tools/test_freeze.py
python3 tools/test_rc_release.py
actionlint .github/workflows/ci.yml .github/workflows/release.yml
```
