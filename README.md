<p align="center">
  <img src="assets/branding/superlink-rounded.png" width="100" alt="SuperLink 标志" />
</p>

<h1 align="center">SuperLink</h1>

<p align="center"><strong>数据库、终端、笔记，一个原生工作台。</strong></p>

<p align="center">简体中文 · <a href="README.en.md">English</a></p>

<p align="center">
  <a href="https://github.com/ealink1/super-link/releases">下载</a> ·
  <a href="#功能亮点">功能</a> ·
  <a href="#支持的数据源">数据源</a> ·
  <a href="#开发与构建">开发文档</a> ·
  <a href="#社区交流">QQ 交流群</a>
</p>

SuperLink 是一个使用 **Rust + GPUI** 构建的原生桌面工具，将数据库管理、SSH 终端和 Markdown 笔记整合到同一个应用中。查数据、连服务器、记排障过程，在 SQL、Shell、Note 三个工作区之间切换，让日常开发和运维更连贯。

项目提供 37 类数据源入口，覆盖关系型数据库、缓存、文档与向量数据库，以及消息和配置服务。应用与驱动采用 Rust 实现，无需 Go 运行时或构建工具链；SQLite、DuckDB 使用各自的原生数据库引擎。

## 功能亮点

| 工作区 | 你可以做什么 |
| --- | --- |
| **SQL · 数据库工作台** | 管理连接与分组，浏览数据库、Schema 和对象；编写和执行 SQL，查看多语句结果、参数、日志与查询历史，保存查询草稿。 |
| **表数据与结构** | 筛选、排序、分页浏览表数据；暂存增删改、预览 SQL 后提交；查看 DDL，按驱动能力编辑字段、索引等结构。 |
| **导入与导出** | 预览并导入 CSV、TSV、JSON、XLSX；导出 Excel、CSV、JSON、Markdown、HTML、SQL，或导出数据库 SQL 脚本，查看进度并取消任务。 |
| **Shell · 终端与服务器** | 使用本地终端与 SSH 多会话，管理主机与凭据，通过 SFTP 浏览和传输文件，查看远端资源与进程监控。 |
| **[Note · Markdown 笔记](docs/note-workspace.md)** | 分屏写作、查找替换、标题大纲、任务清单、多级分组和标签。支持 1 万篇笔记、重启续写、历史版本、草稿恢复、跨设备加密备份和 Markdown 导入导出。 |
| **外观与连接保护** | 切换浅色/深色主题，调整字体；加密保存凭据，校验 SSH 主机指纹，对支持的操作使用只读或写入保护。 |

各数据源的可用操作取决于协议、方言和驱动能力，不能将所有入口视为具备相同的 SQL、事务或结构编辑能力。

## 支持的数据源

| 类别 | 数据源入口 |
| --- | --- |
| MySQL 及兼容服务 | MySQL、MariaDB、GoldenDB、DiRoS、StarRocks、Sphinx、OceanBase（MySQL 模式） |
| PostgreSQL 及相关服务 | PostgreSQL、Kingbase、Vastbase、openGauss、GaussDB、HighGo |
| 其他关系型与分析数据库 | Oracle、SQL Server、SQLite、DuckDB、达梦、IRIS、Caché、ClickHouse、Trino |
| 时序数据库 | TDengine、IoTDB |
| 缓存、文档与搜索 | Redis、MongoDB、Elasticsearch |
| 向量数据库 | Qdrant、Chroma、Milvus |
| 消息与配置服务 | Kafka、MQTT、RabbitMQ、Pulsar、RocketMQ、Nacos |
| 自定义连接 | 映射到所选的受支持 SQL 协议 |

OceanBase 的 Oracle 模式也有独立协议适配。完整实现路径、认证差异及联调边界见[驱动迁移清单](docs/plans/2026-11-02-pure-rust-drivers.md)。

## 下载与使用

前往 [GitHub Releases](https://github.com/ealink1/super-link/releases) 下载 SuperLink，按操作系统和处理器架构选择该版本提供的安装包。

当前发布目标为 **macOS 与 Windows**。本仓库已有 macOS 原生构建与运行验证；Windows 原生环境仍需补充验收。Linux 桌面版本暂未发布。

项目持续开发中。SQLite、DuckDB 已有实际引擎验证；其他远程数据源、SSH/SFTP 的服务版本和部署组合仍需在对应环境验证。当前功能记录见[功能对齐清单](docs/plans/2026-11-02-fyne-parity.md)，原生验证记录见 [design-qa.md](design-qa.md)。

## 社区交流

欢迎交流使用体验、反馈问题和提出建议。

- **QQ 交流群：1135082583**，使用手机 QQ 扫描下方二维码加入。
- **问题反馈与功能建议：**[GitHub Issues](https://github.com/ealink1/super-link/issues)。反馈问题时请附上系统、应用版本和复现步骤，并移除密码、令牌、连接串及业务数据。

<p align="center">
  <img src="assets/community/qq-group-1135082583.png" width="238" alt="SuperLink QQ 交流群二维码，群号 1135082583" />
  <br />
  <strong>SuperLink QQ 交流群 · 1135082583</strong>
</p>

## 开发与构建

需要 Rust stable（最低 Rust 1.89）、Python 3 和对应平台的原生构建工具。驱动构建还需要 C/C++ 工具链及 protoc。macOS 环境说明和 crate 结构见 [Rust 开发文档](rust/README.md)。

```sh
# 运行工作区测试
cargo test --manifest-path rust/Cargo.toml --workspace

# 快速回归，包含发布脚本和工作流检查
make -k -j 3 quickcheck

# macOS 深度验收，覆盖驱动、千万行数据、工作区恢复及临时安装升级
make -k -j 3 local-acceptance

# 构建全部数据源驱动
python3 tools/build.py --all-drivers --skip-app

# 构建并启动或重启仓库开发版
python3 tools/dev_run.py

# 生成当前平台的发布包
python3 tools/build.py --package
```

回归命令需要 Python 3.11 以上、Rustfmt、Clippy 和 actionlint。macOS 还需要 psutil、普通用户图形会话，深度验收需保留历史 Git 标签。深度验收使用临时目录，不调用外部数据库，不启动或等待八小时长稳。

`make run` 和开发启动脚本默认使用独立的 `bin/dev/data` 工作区，可以与已安装版本同时运行。开发启动仅维护仓库内的开发产物和进程，不替换 `/Applications/SuperLink.app`。

确需使用安装版的数据目录时，可显式运行 `python3 tools/dev_run.py --shared-data`；同一数据目录一次只能由一个应用进程打开。

更多资料：

- [Rust 重写设计](docs/plans/2026-10-27-rust-gpui-rewrite.md)
- [驱动实现与验证边界](docs/plans/2026-11-02-pure-rust-drivers.md)
- [功能实现与验收记录](docs/plans/2026-11-02-fyne-parity.md)
- [上游来源与改动记录](UPSTREAM.md)

`docs/archive/go-app/` 保存原 Go/Fyne 版本的历史设计、截图与验收资料，仅用于追溯；当前源码、构建和运行链使用 Rust。

## 许可证与致谢

SuperLink 采用 [Apache License 2.0](LICENSE)。驱动、图标、字体和其他第三方资源的许可证与署名见下方文件。

详情见 [NOTICE](NOTICE)、[UPSTREAM.md](UPSTREAM.md) 和 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
