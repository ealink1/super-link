# SuperLink development

- Product names, release titles and application download filenames use the exact brand `SuperLink`. Preserve upstream attribution and existing immutable release records.

- Implement the accepted full feature and visual parity design in `docs/plans/2026-10-01-superlink-parity-design.md`; this supersedes the original Alpha scope. JVM management remains excluded.
- Do not implement AI assistant / chat features (AI 助手、对话面板、模型/API Key 配置等)：用户已明确要求永久移除且以后不得再加入。任何新增功能也不要引入同类 AI 对话入口。
- Do not use a browser for testing unless the user explicitly requests browser tests.
- 每次修改完成并通过相关验证后，自动重新构建并重启项目，运行最新代码，无需用户再次要求重启。该自动构建只作用仓库内的开发产物与本地进程。
- 不得自行覆盖或替换用户机器上已安装的版本包（如 `/Applications/SuperLink.app`）：不自动执行 `ditto`/`cp` 安装到 `/Applications`、不自动改版本号安装、不自动杀掉已安装应用进程做替换。安装或升级只能由用户自己确认，或由用户主动在应用内点击「检测更新」触发。
- Native Rust/GPUI implementation; application and domain crates must not depend on UI frameworks. No Go source, modules or Go runtime/build dependencies.
- New authored production files: target 400 lines, maximum 800. Keep functions small and scoped.
- Preserve reviewed upstream resources and Rust vendor attribution; record changes in `UPSTREAM.md`.
- Pass request contexts to I/O, bound result memory, and release sessions, subscriptions and processes.
- Never persist plaintext credentials or log passwords, DSNs, tokens, or query results.
- Keep UI updates on the GPUI thread. Do not perform I/O in rendering or event callbacks.
- Verify changes with meaningful tests, static checks, and native builds; report unverified environments honestly.
- 开发版与已安装版必须能同时运行：`tools/dev_run.py` 默认使用独立的 `bin/dev/data` 工作区，不得改回复用 `~/Library/Application Support/SuperLink` 等安装版目录。工作区进程锁按数据目录加锁，共用目录会让两者互相顶掉；确需读写同一份数据时由用户显式加 `--shared-data`。
- 构建产物只保留最新一份：打包、发布校验和临时构建完成后，删除不再使用的旧产物目录（如 `bin/release-check`、`bin/rust-release-check`、`bin/package-check`、`bin/dev/package-check` 及 `bin/dev/data.bak-*` 备份），不要累积历史构建目录占用磁盘。保留 `bin/dev`（当前开发版）、`bin/drivers`（驱动 agent）和必要的源码缓存；`rust/target` 由 cargo 自行管理，不做手工清理以外的特殊处理。
- Do not commit or push unless the user requests it.
- Git 提交描述使用中文，保留 `fix:`、`feat:` 等类型前缀，例如：`fix: 将 macOS 工作区选中样式改为绿色下划线`。
