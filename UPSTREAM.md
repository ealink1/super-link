# Upstream provenance

SuperLink is a Rust + GPUI desktop application. Application services, drivers,
SSH/SFTP, update helper and asset tools are implemented in Rust. This branch has
no Go source files, Go modules, Go compiler requirement or Go child process.
SQLite and DuckDB use their bundled native database engines through Rust crates;
OS frameworks and Cargo dependencies retain their own licenses.

## 2026-12-22 数据库 SQL 导出与运行外部 SQL

参照本地 GoNavi（3bc520b11，Apache-2.0）中 methods_file_export_*、
methods_file_sql_exec_*、sql_split_stream 与导入导出工作台的行为，在 Rust 和 GPUI 中实现导出格式、
对象及字段选择、批量导出和外部脚本预检执行。文件标识使用 SuperLink。复用 Cargo.lock 已有的
flate2 进行流式 gzip 解压，沿用 encoding_rs 解码。未引入 Go 运行时或复制前端资产，保留原有授权声明。

## 2026-12-19 Note 保存、检索与预览

本地修正加密笔记快照缺失提示、退出保存与版本同步、文档切换及批量导入导出。调整分组检索和 Markdown 预览缓存，继续使用工作区的 pulldown-cmark、GPUI、async-channel 与原子文件写入逻辑。未增加第三方依赖，未更改上游资源、授权声明和笔记存储格式。

## 2026-12-19 Shell 弱网与原生绘制验收

本地调整 SSH 连接中断判定、SFTP 写入队列和暂存文件清理、GPUI 可见行复用和空白列绘制。新增仅限回环地址的延迟与断开测试、Windows 原生测试步骤及可选 shell_render 原生窗口示例。示例复用工作区的 superlink-infra 和 tempfile，仅作为开发依赖。未修改上游 SDK、资源或授权声明。

## 2026-12-19 Shell 终端与文件传输

本地调整 GPUI 终端排版缓存、历史查找和复制、会话标签与主机监控轮询。沿用 russh 和 russh-sftp 的已认证连接与独立通道，终端 crate 复用工作区已有的 tempfile 3 暂存下载，完成后按不覆盖策略发布。新增本地回环与短时对照测试。未修改第三方源码、资源或授权声明。

## 2026-12-18 发布前 P0 验收

本地修正 PostgreSQL 转发地址、手动事务空闲期限和请求取消，SSH 传输结束后回收本地监听与转发任务。新增 SQLite 长稳采样、进程暂停恢复和隔离网络验收。验收工具使用本地 psutil、PostgreSQL 16 Alpine 容器、OpenSSH 及 Linux netem，依赖仅供验收使用。未改动上游资源、Rust vendor 或应用运行时依赖。

## 2026-12-18 Beta 验收

本地调整 CSV 流式导出、命令参数绑定、MongoDB 游标、Redis 错误提示、向量库探测，以及 GPUI 结果栏和连接监控。新增的 Rust 验收示例和 Python 故障代理使用合成数据。验收时单独运行 PostgreSQL、Redis、MongoDB、ClickHouse、Qdrant 容器，镜像和数据均不随 SuperLink 分发。未修改上游资源、第三方授权或应用运行时依赖。

## 2026-12-18 多数据库验收

本地调整 SQLite 目录和外键解析、PostgreSQL 特殊浮点解码及跨库同步校验。验收工具使用调用者提供的 D. Chen (2015) [Online Retail](https://doi.org/10.24432/C5BW33) 数据集，来源为 UCI Machine Learning Repository，许可为 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)。工具增加行号、将单价转为万分之一英镑的整数并抽取跨库样本。数据集和临时数据库均不随仓库或应用分发。应用运行时依赖及上游署名不变。

## 2026-12-18 长事务、全表同步与监控

本地 Rust 服务与 GPUI 实现手动事务、全表同步、全库关系图和连接采样，复用现有驱动、图标和摘要算法，依赖与第三方署名不变。

## 2026-12-18 数据库分析与同步

本地实现执行计划、语句耗时、事务批次、外键关系视图、数据对比和结果集操作。沿用现有原生驱动、绑定参数及 GPUI 组件，未引入第三方资源或依赖。

## 2026-12-18 SQL 工作效率

本地 GPUI 增加命令搜索、收藏与最近访问、任务定位、SQL 编辑工具、行详情与变更对比。沿用现有词法分析、草稿及设置服务，无新增第三方资源或依赖。

## 2026-12-18 工作区与主题调整

本地 GPUI 导航、连接树、首次启动页、查询与表格统一使用共享主题和行高偏好。沿用已有图标与字体，未变更来源、署名或第三方依赖。

## 2026-12-18 查询与关闭保护

本地 Rust 实现复用现有 SQL 分句器，按标签管理查询、编辑器和结果状态，并增加生产环境和草稿确认。未更改上游资源或第三方依赖。

## 2026-12-11 品牌名称清理

中英文 README、设计与验收记录、代码注释和 QA 路径使用 SuperLink 或功能名称。
原始资源的许可证、署名、来源和哈希继续保留在专用记录中。

## Historical attribution

The original application and reviewed protocol behavior derive from
[Syngnat/GoNavi](https://github.com/Syngnat/GoNavi), Apache-2.0, pinned at
`6e20b6ddf56b2ae76f7e5d5c6a3505cef1edc871`. `LICENSE` and `NOTICE` preserve that
attribution. Go/Fyne source was retired on 2026-11-02 at the user's request.
Earlier implementation notes are retained as historical material in
`docs/archive/go-app/upstream-history.md`; they do not describe current runtime dependencies.
The old adaptation patch and Go module manifests were removed together with the Go source.
Original source remains available through Git history and the `main` branch.

## Reviewed Rust adaptations

- `rust/apps/driver-agent` replaces all 37 former process entry points. MySQL and
  PostgreSQL compatible products share their protocol implementations; Oracle,
  Dameng, SQL Server, IRIS/Caché, IoTDB and message services have dedicated adapters.
  The binary reports `implementation: rust` and `json-lines-v3-rust`, preventing
  accidental use of legacy Go agents. Connection-scoped processes bound requests,
  responses and preview results; typed IPC preserves int64, exact decimal text,
  binary values and NULL. SQLite/MySQL/PostgreSQL exports read cursor chunks.
  MySQL Navicat script tunnels retain their bounded binary response protocol;
  scripts refuse cross-request transactions. Oracle service names, catalog schema
  selection, DuckDB file paths and virtual message catalogs stay separate.
- IRIS/Caché list framing, credential obfuscation and SuperServer requests were
  ported from `caretdev/go-irisnative` (MIT). Its original license is retained in
  `third_party/protocol-licenses/go-irisnative-MIT.txt`. No Go source is linked or launched.
- HighGo authentication code 13 and the two-stage SM3 password response follow
  the former MIT `highgo-pq` adapter. Original license:
  `third_party/protocol-licenses/highgo-pq-MIT.txt`.
- `rust/vendor/tokio-opengauss` and `rust/vendor/opengauss-protocol` preserve
  crates.io 0.1.0 sources and original licenses. Reviewed changes add HighGo SM3
  authentication and remove protocol debug output from stdout.
- `rust/vendor/dameng` preserves the MIT dameng 0.1.0 crate. Reviewed changes bound
  protocol/LOB allocation, enforce exact frame reads, stop timeout polling,
  bound retained fetch rows, preserve verified TLS options and correct UTF-8/quoted
  placeholder substitution in the OPE fallback. The crate archive omits its license text; the original
  `LICENSE.txt` is retained from https://github.com/rarnu/rust-dameng.
- `superlink-tools` replaces the previous Go icon and catalog ZIP generators.
- `rust/vendor/xattr` preserves the MIT/Apache-2.0 xattr 0.2.3 crate that GPUI's
  HTTP client pulls in. Reviewed changes redeclare the "no attribute" errno per
  platform (`ENODATA` on linux/android, `ENOATTR` on BSD/macOS) because upstream
  referenced `libc::ENOATTR` unconditionally and does not compile on Linux, and
  replace the deprecated `libc::uint32_t` alias with `u32`.


`docs/upstream-import.json` records source/current hashes for retained resources,
licenses and Rust forks. `docs/rust-upstream-adaptations.patch` records the Rust
fork diffs against the crate archives. Run `python3 tools/verify-upstream.py` after
changes; provenance updates require review of changed source and hashes together.

## Assets and notices

Interface assets retain source paths and hashes in `assets/superlink/sources.json`
and `assets/shell/sources.json`. Lucide shell icons retain their original license.
Noto Sans SC and historical renamed font derivatives retain OFL/license texts in
`assets/OFL.txt` and `third_party/fonts`. Trademark rights are not transferred by
source-code licenses. Translation resources remain under `internal/upstream/i18n`;
they contain JSON/ZIP data only. Unused historical TypeScript helpers were retired.

`THIRD_PARTY_NOTICES.md` is generated from Cargo metadata and available original
license files by `python3 tools/generate-notices.py`. Cargo.lock pins dependency
versions. Platform SDK/database-engine license terms remain applicable.

## Verification limits

Pure Rust source/build/runtime replacement and native functionality are distinct
from live service compatibility. The current service/network verification matrix
and unsupported combinations are tracked in
`docs/plans/2026-11-02-pure-rust-drivers.md`; compile/identity probes do not constitute
live integration acceptance of all 37 products. JVM management remains excluded.

## 2026-11-02 Shell monitor parity assets

`assets/shell/monitor-*.svg` retains the original project's
`monitorMetricIcon` geometry from `9816f626^:internal/ui/shell_monitor_cards.go`.
Only the standalone SVG wrapper/currentColor binding changed. Exact immutable
source revision and new SVG hashes are recorded in `assets/shell/sources.json`
under `project_assets`; these project drawings are not labeled as upstream
Lucide originals. No historical Go source was restored to the working tree.

## 2026-11-03 SQL 工作区交互参考

按用户提供的参考截图和已安装原生应用的只读界面观察，独立实现 Rust/GPUI
SQL 工作区：连接树常驻及类型分组、多表标签、可调整列宽的滚动网格、底部分页、
字段类型、JSON 预览、单元格完整值查看/复制与暂存变更保护。
未复制参考应用的代码、图标或打包资源；继续复用现有已归档资源与 SQL 安全构造器。

### SQL 表分类补充

继续基于用户截图及原生界面只读观察，独立实现列/索引/外键/触发器分类与
右侧结构浏览联动、数据库范围已存查询与行数标注。分类复用既有已归档 SVG，未新增
参考应用的代码或二进制资源；外键和触发器编辑未声称已迁移。

### 2026-11-03 可编辑字段设计器

按用户提供的字段设计器截图及已安装原生界面的只读观察，独立实现 Rust/GPUI
字段草稿、类型候选、字段属性、多选、增删/插入/排序、字段复制粘贴、目标表复制与表备注。
新增纯 SQL 变更计划与应用层完整元数据回读、保存前冲突检查。MySQL 字段变更合为一条
ALTER TABLE，字段改名/排序保留已有复合主键顺序；提交时仅规范当前连接的字符串转义模式。
修正原有 MySQL DDL COMMENT/DEFAULT 使用 CONVERT 表达式导致的语法错误；查询过滤字面量
编码保持不变。

### 2026-11-03 表格横向滚动条

按用户标注的底部滚动条独立实现常驻轨道、比例滑块、拖动和轨道定位，复用表头与数据
共同的 ScrollHandle。补齐 SQL 工作区/滚动容器宽度约束，防止宽表撑开外层导致滚动范围为零；
纵向区限制滚动轴并显式转发横向滚轮/Shift 滚轮。

### 2026-11-03 滚轮方向修正

按用户明确交互规则，在数据网格滚轮事件的捕获阶段统一分发：普通 Y 滚轮只操作纵向数据，
Shift+Y 只操作横向列；兼容平台已转换为 X 的 Shift 滚轮与触控板横滑。阻止嵌套原生滚动器
再次处理同一事件，并禁用滚动轴自动映射。

### 2026-11-03 表头悬停与排序入口

字段表头新增原生 GPUI tooltip，显示完整字段名、类型和已加载的主键/空值/默认值/注释等元数据。
移除整块表头单击排序，改由独立排序箭头触发，避免查看被截断字段时意外重新查询。

### 表头控件尺寸样式补充

按用户参考图将单一排序字符替换为紧凑漏斗与上下三角，控件靠首行对齐，排序激活方向高亮。
漏斗复用现有 SVG 并打开当前字段的筛选区；上下三角独立绘制，未复制参考应用资源。

### 2026-11-03 连接树双击展开

按用户要求，分组、连接、数据库和对象目录名称改为双击展开/收起；小箭头继续单击切换，并阻止事件冒泡。保留表名称双击打开数据与箭头展开结构的交互，使用原生 GPUI 实现。

### 2026-11-03 表对象预览

依据用户提供的对象列表参考图，在数据库与表目录名称单击时打开表对象预览，保留双击折叠与箭头操作；预览支持名称搜索、刷新、已加载行数和双击打开表数据。采用现有 Rust 元数据缓存及 GPUI 控件，未复制第三方代码或资源。

### 2026-11-04 固定对象入口

依据用户参考，将 SQL 表标签栏左端改为始终显示、不可关闭的固定“对象”入口，表标签在右侧独立滚动。入口复用当前表数据库或最近对象范围，使用现有原生 GPUI 与对象预览逻辑。

### 2026-11-04 查询与表统一标签栏

依据用户参考图，将查询标签提升到外层工作区，与固定对象入口及表标签共用一行；采用紧凑 30px 栏高、单行标题、细分隔线与小图标，保留查询草稿切换/关闭/新建逻辑。全部为原生 Rust/GPUI 自行实现，未复制参考应用资源。

### 2026-11-04 SQL 标签右键关闭菜单

按用户框选参考，为查询和表标签增加关闭、关闭其他选项卡、关闭右侧选项卡、全部关闭。按可见混合顺序计算目标，固定对象入口不参与关闭，批量操作预先检查表暂存变更与运行状态；沿用原有 Rust 标签释放逻辑，未复制第三方代码或资源。

### 2026-11-04 标签溢出入口

按用户参考移除统一标签栏末尾的新建加号，改为右端固定双箭头“»”入口。原生弹层列出打开的查询与表标签，标记当前标签并支持切换；新建查询保留顶部入口。使用原有 GPUI 组件自行实现。

### 2026-11-24 新建连接表单对齐

依据用户指出的「新建连接与 Fyne 版差距」，按 `main` 分支 `internal/ui/connection_forms.go`、`connection_network.go`、`connection_advanced.go`、`datasource_picker.go` 重建表单：新建先进入带分类计数与搜索的数据源选择器；表单分为「基本 / 网络与安全 / 外观 / 高级」，补回连接串解析/生成/复制、连接参数、数据库显示过滤、拓扑与节点地址、生产连接保护四项、SQLite/DuckDB 文件选择、类型说明、环境与分组、外观图标与颜色（侧栏使用 `iconType`），SSL 验证模式恢复 `required/preferred/disable/skip-verify` 并补充 CA 校验，超时上限改为连接 120 秒、查询 3600 秒，端口按旧版允许留空。原生驱动新增连接串/连接参数合并（MySQL charset、PostgreSQL application_name/options/connect_timeout）。纯 Rust/GPUI 自行实现，未复制 Fyne 代码或资源。

### 2026-11-28 发布签名工具改为 Rust 实现

`main` 分支的发布链路由 Go 的 `cmd/release-sign` 签出更新清单。本分支禁止 Go 源码与 Go 构建依赖，因此在 `superlink-tools` 中新增 `sign` 子命令等价实现：读取 `tools/build.py` 产出的 `assets-*.json`，用 `Manifest::to_signed_bytes()`（两空格缩进 JSON 加结尾换行）编码，以 Ed25519 签名并写出 `manifest.json` 与 `manifest.json.sig`。编码与 Go 工具逐字节一致，`sign::tests::matches_the_published_wire_format` 用固定密钥与固定清单的已知答案锁住这一格式，既有签名清单继续可验。签名前先核对每个文件的体积与 SHA256、下载地址版本，并与 `SUPERLINK_RELEASE_PUBLIC_KEY` 核对私钥推导出的公钥，签名后再用公钥自验一遍才落盘。同时补齐 `tools/verify_release.py`、`tools/release_notes.py`、`tools/publish_release.py` 与 `.github/workflows/release.yml`，把发布校验、说明渲染与草稿发布接到 Rust 产物上；受 GPUI 依赖配置限制，发布矩阵暂时只覆盖 macOS 与 Windows 各两种架构。

### 2026-11-29 openGauss 分支的 ring 版本

发布矩阵加入 Windows ARM64 后，`rust/vendor/opengauss-protocol` 依赖的 `ring 0.16` 无法完成构建：该版本的 BoringSSL 缺少 `__int128`，在 MSVC ARM64 上退化为未定义的 `BN_ULLONG`。保留的上游分叉只用到 `ring` 的 `hmac` 与 `pbkdf2`，两版 API 兼容，因此把依赖要求改为 `0.17`，让整个工作区统一到已在依赖图中的 `ring 0.17.14`；`hmac`/`pbkdf2` 的已知答案测试保持通过，源码未改。依赖变更记录在 `docs/rust-upstream-adaptations.patch` 与 `docs/upstream-import.json`。
同一分叉的 `rust-crypto 0.2.36` 在 ARM64 上要求 MSVC 的 `ml.exe`（x86 汇编器），
它只用于一次 SHA256 计算；分叉本身已依赖纯 Rust 的 `sha2 0.9`，因此改用
`sha2::Sha256` 的 `update`/`finalize`，并移除 `rust-crypto`。

### 2026-12-08 原生界面视觉细化

按用户要求参考本地 ui-ux-pro-max 技能的紧凑工具型布局建议，调整共享明暗主题、侧栏分层、连接空状态及工具按钮尺寸。连接选中和状态提示改为主题语义色，改善深色模式可读性。沿用既有 GPUI 组件与资源，未引入第三方代码、字体或图像。

### 2026-12-09 Shell 首次监控采样显示

修正远程首次采样从空的速率列表统计出「0 核」的问题，概览及 CPU 详情优先使用已采集的 CPU 核心计数，并排除汇总项；本地主机沿用 sysinfo 核心列表，缺失信息显示未知。概览负载仅展示 1/5/15 分钟均值，不再输出任务数及 PID，并为紧凑卡片添加宽度约束和省略显示，防止文字越过卡片。保留两次采样后计算使用率的行为。全部为现有 Rust/GPUI 代码的独立修正，未引入上游代码或资源。

### 2026-12-09 SSH 主机表单布局

依据用户提供的新建主机截图，参考本地 UI/UX Pro Max 与 frontend-design 技能，独立重排原生 GPUI 表单：连接与认证为主栏，系统及管理信息为辅栏，窄窗口可换行；统一字段标签、输入框、分段选项与勾选框，标题及操作栏固定，表单内容独立滚动。首次连接的指纹改为主题感知的警示卡片，完整指纹横向滚动查看，核对操作留在卡片内；测试状态、删除确认及原有凭据处理逻辑继续复用。未新增第三方代码、字体或资源。

同日根据用户反馈，将测试进度、结果和指纹确认从字段滚动区末尾移到操作栏上方的固定区域，避免结果位于可视区之外；重新测试及保存时清除旧指纹提示，确认测试仍仅信任已核对且地址、端口、用户一致的指纹。字段内容禁止纵向压缩，使用原有中部滚动。未修改 SSH 连接及超时策略。

### 2026-12-09 主机管理页视觉整理

依据用户提供的页面截图，参考本地 UI/UX Pro Max 与 frontend-design 技能，独立调整现有 Rust/GPUI 主机页：标题显示主机与分组数量，分组侧栏收窄并增加数量标记，标签改为可选筛选块，工具栏显示当前结果数量并统一刷新与视图切换。卡片从 260px 缩至 204px、列表行从 120px 缩至 88px；名称、系统、地址、备注和标签分层展示，空备注隐藏，无标签时展示所属分组，延迟及连接动作统一放在卡片底部。长字段限制宽度，延迟使用主题语义色与适合小字的色阶；空状态支持新建或清除筛选。沿用原有搜索、隐私、测速、连接与更多菜单逻辑，未新增上游代码或资源。

同日修正本次视觉调整引入的启动崩溃：GPUI 0.2.2 对同一控件重复调用 hover() 会在 debug 构建断言失败，公共按钮及「新建主机」叠加设置触发了该断言。普通、选中、主要按钮的样式与唯一悬停声明集中到独立构建函数，新增直接构建实际按钮的明暗主题回归测试，先复现断言再验证修复；开发启动脚本观察时间从 1 秒延长至 5 秒，覆盖初始渲染阶段的提前退出。未修改 GPUI 上游代码。

按用户随后标注，移除主机页顶部整条标题与汇总区域，将隐私模式、新建主机移到搜索工具栏内、搜索框左侧；原有操作提示同步移入工具栏，主机列表整体上移。继续复用修正后的按钮构建函数。

按用户最新要求，将工具栏中的隐私模式、新建主机调整至最右侧，排列在搜索、刷新和视图切换之后。

按用户随后标注的列表视图继续细化：列表从独立 88px 卡片改为统一面板内的 72px 行，固定表头与分组、SSH 延迟、操作列，主机身份及地址弹性伸缩；分组与标签单独展示，备注保留在地址旁。增加细分隔线、悬停背景、无缓存时的「待测速」提示及窄窗口横向滚动；卡片/列表切换补充文字标签，更多菜单提升绘制层级并支持点击外部关闭。继续使用现有 Rust/GPUI、主题令牌及已审核图标，未引入第三方代码或资源。

### 2026-12-09 终端会话与监控侧栏整理

按用户截图及认可的评估方案，独立调整 Rust/GPUI 终端页面：会话标签以主机名为主，主题强调色下划线表示选中，独立圆点表示连接状态；终端边距统一为 12px，保留等宽网格。监控主机摘要分层显示别名、身份、运行时间和去重后的系统/内核信息；指标统一字号与语义色，分区和网卡合并为分隔列表，保留原有视图入口及采集频率并显示刷新/暂停状态。监控底部仅保留目录摘要与 SFTP 入口，文件/目录计数及体积移至 SFTP 页面，未读取时不伪报零。

趋势绘图拆分为独立模型与渲染模块，固定绘图区高度及最小尺寸，补充百分比/流量刻度、最近 60 秒时间轴、当前值、单点标记和采样不足提示，拒绝过期、未来及非有限数据，保留真实零流量与峰值；最多读取 60 个样本。磁盘概览与列表共同使用已采集的文件系统百分比，避免预留块导致的 74%/78% 口径差异。新增针对图表样本状态、流量范围、磁盘预留空间和内核去重的回归测试。未新增外部代码、字体或图像资源，未修改远程采集与 SSH 信任逻辑。

按用户随后框选，移除 Shell 左侧图标栏底部的设置入口，并删除仅供该入口使用的跳转方法。

### 2026-12-09 SFTP 侧栏功能与布局修整

依据用户反馈，独立整理 Rust/GPUI SFTP 文件视图。路径先通过服务器 REALPATH 解析并与列表一起确认；上级、上传和刷新使用已加载目录，避免输入框中尚未打开的路径改变操作目标。会话重置清理目录/选择/编辑状态，原生文件选择器异步返回时同时校验会话代数和目录任务，下载限制为选中的普通文件。重命名、权限编辑与删除确认分开展示，禁用不适用操作；错误、空目录、加载与无匹配状态明确区分，刷新失败保留原有列表。

布局改为有边框的路径与搜索栏、独立操作栏、占满余高的双行文件列表和底部状态；使用已有 SVG、主题色和原生输入组件，移除重复统计与单页分页。文件视图、操作、传输及监控轮询拆为小模块，沿用后台 I/O、取消、进度、分页与传输覆盖保护。扩充本地 SFTP fixture，使 REALPATH 返回服务器命名空间路径、READDIR 分批响应并包含点目录，验证相对路径、多批列表、错误/空目录与现有完整文件操作。未引入新第三方代码或素材，未修改 SSH 信任机制及用户安装版。

按用户随后框选反馈，移除 SFTP 单击选中后底部自动展开的详情/操作面板。单击仅高亮，双击继续打开文件夹；原有打开/下载、重命名、权限与删除移至显式右键菜单，菜单在点击外部、取消、开始文件任务及会话重置时关闭，并自动限制在窗口边界内。保留底部精简状态信息。

### 2026-12-09 从电脑拖拽文件上传到 SFTP

原生 GPUI 文件列表新增 ExternalPaths 拖拽接收和高亮边框，拖入的普通文件上传到当前已加载目录；连接未就绪或任务繁忙时不接收。原生文件选择器同步支持多选，共用后台批量上传 API，最多 100 项；顺序流式上传、累积字节进度、失败项继续与取消停止，沿用现有 8 GiB 单文件上限、同名保护及临时文件清理。批量完成后刷新列表，显示成功数、体积、取消状态及有界失败原因；文件夹不递归上传。新增真实本地 SFTP 多文件、中文名称、累积进度、部分失败、取消清理及数量限制回归测试。沿用已安装 GPUI 和现有资源，未引入外部代码或素材。

### 2026-12-09 终端文字排版与网格几何

按用户截图反馈调整原生终端显示：背景使用主题 surface、水平留白 20px/垂直 16px；终端独立正常字重等宽字体、关闭连字及字距调整，行高按字号计算并取整。保持远程输出与 VT 解析原样。主题色插入光标按字形居中且仅在终端聚焦时显示，选择高亮跟随主题。鼠标命中和像素滚动改为复用实际绘制行高，避免视口余高被均摊造成靠下文字选择偏移。新增行定位与支持字号范围内的光标/整像素网格回归测试。未新增资源、字体文件或第三方代码，未更改服务器配置。

### 2026-12-09 更新包自动清理

独立扩展 Rust 更新辅助程序：在替换应用前有界快照当前工作区 updates 内的历史版本目录及 SuperLink 平台 ZIP，只有新版本健康握手与成功报告写入均完成后才删除不高于本次版本的已用更新包。保留更高版本、后续新建或已改写的文件、符号链接、未知文件、辅助程序、状态备份及应用回滚备份；清理失败仅提示，不触发健康版本回滚。新增历史目录/ZIP 清理、失败保留、并发下载与符号链接保护回归测试。未引入第三方代码或资源，未操作安装版目录。

### 2026-12-09 设置中心视觉整理

依据用户截图，参考本地 brainstorming 与 UI/UX Pro Max，独立调整 Rust/GPUI 设置中心：侧栏使用分区图标、柔和选中态和本机工作区页脚，内容增加分区标题与说明，面板最大宽度扩为 880px。关于页统一版本摘要、存储说明、更新状态和诊断信息层级，长路径独立横向滚动；移除重复版本与技术栈徽章。主题、结果上限、连接与驱动操作统一尺寸和交互反馈，更新忙碌时显示状态与取消入口。设置视图拆为小模块，继续复用原有主题、图标、后台任务和更新安全流程，未引入第三方代码或资源。

### 2026-12-10 旧版更新器升级后的缓存清理补偿

修复从旧版本升级时仍运行旧 helper、导致首次升级未执行新清理逻辑的问题：后续更新验证请求和暂存包身份后，使用新包内的 helper；新应用健康握手后在后台有界等待本次 token/版本对应的成功报告，再删除握手前快照中的已用更新包。普通启动读取成功报告时补清理已确认版本的历史目录和 ZIP。兼容启动报告已归档的竞态，失败、取消及其他更新尝试的旧报告均不能授权本次清理。健康文件写入与清理从 GPUI 首帧回调移到后台。新增旧/新 helper 来源、延迟成功报告、归档报告、失败/取消保留及历史缓存补清理测试；未新增上游代码或资源。

### 2026-12-10 表数据列宽与可读性

依据用户查询结果/直接打开表的对比截图，复用既有字符宽度估算，将表数据初始列宽改为按列名、类型/主键及当前页前 24 行内容计算，最多读取每值 120 字符、避免为测量序列化大型 JSON。自动宽度在接收结果时缓存，渲染与查找滚动共用；保留用户拖动宽度，增加整体与单列恢复自动宽度。整理双层表头、筛选/排序目标、30px 行高、SVG 勾选、淡分隔、悬停和主题选中态，工具栏显示表名与已选行数；沿用现有编辑/复制/筛选/分页流程。新增日期、路径、中文、极值、采样、手动覆盖与列布局变更回归测试。未新增第三方代码或视觉资源。

### 2026-12-10 表格滚动渲染开销优化

针对用户反馈的内容滚动卡顿，直接打开表与查询结果共用 GPUI 原生 uniform_list，仅构建可见行；按水平视口及相邻列预留裁剪列控件，用占位宽度保留完整滚动范围和表头/单元格对齐。查询结果每列每帧只估算一次宽度，不再逐单元格反复采样。表工作台滚轮保留像素级和惯性增量、Shift 横向映射，位移改变时只通知当前视图，滚到边缘不再强制全窗口刷新；查找定位继续使用原有坐标与滚动句柄。长文本先截断再复制，修正 shorten 按全文长度预留预览内存的问题。新增宽表可见范围、变宽列对齐、像素小数位移/边界和长文本预览内存限制回归测试。未添加缓动动画、UI 框架或第三方代码，未使用浏览器。

### 2026-12-10 Shell 终端滚轮事件修复

修复终端对每次触控板增量单独取整导致小幅滚动丢失，以及全屏应用开启鼠标上报后仍收到方向键的问题。VT 模型记录 1000/1002/1003 鼠标跟踪与 1006 SGR 编码模式，滚轮优先按应用协议发送带单元格位置及修饰键的上下滚动事件；普通 Shell 继续滚动本地输出历史；按用户要求彻底移除滚轮转方向键，未开启鼠标跟踪且无本地历史的备用屏不向输入队列发送内容，历史输入仅由键盘上下键触发。累计小数行，手势开始、方向或处理目标改变时丢弃旧余量，单次事件工作量有界，历史到达边缘时不重复刷新。增加协议模式开关/复位、坐标边界、慢速触控板、模式切换及历史行内容回归测试。沿用现有 Rust/GPUI 与 vte，未新增第三方代码或资源，未使用浏览器。


### 2026-12-10 设置中心关于页层级与密度优化

依据用户正式版设置中心截图，在现有未提交设置视图基础上继续整理：侧栏分为工作区和维护与支持，内容列居中，应用摘要使用已有品牌图标及单一版本信息；软件更新将状态和操作并排，支持窄布局换行，检查结束同步页面状态。更新已准备时仅打开既有安装确认界面，不自动安装。存储信息独立分组，工作区路径可复制、长值可横向查看；诊断默认折叠、按需展开，仍使用后台采集结果。拆出导航与更新面板模块，沿用现有 Rust/GPUI、主题及已审核资源，未新增第三方代码或图像，未使用浏览器，未操作安装版。


### 2026-12-10 数据库节点右键导出 SQL

根据用户要求，数据库节点右键新增「导出 SQL / 仅结构 / 数据和结构」，通过原生保存窗口选择新 SQL 文件，固定右键目标的连接身份、修订号及数据库。新增无 UI 依赖的应用适配层复用文件导出器，原生 MySQL/SQLite 和已验证 agent 复用单次会话，流式导出全部表数据，按列类型恢复二进制值并排除生成列。驱动目录扩展带类型的 getTableObjects，保留既有 getTables；对可读取精确 DDL 的旧驱动兼容回退，其余不具备对象类型的旧驱动明确提示升级。现有导出器仍只处理表，视图不作为可写数据表导出。

任务在后台读取凭据、元数据、流式结果与写盘，GPUI 只读取有界进度快照；支持取消、防重复与退出等待，单次输出沿用 8 GiB、10000 对象等限制，取消/失败清理临时文件并保留已存在的输出文件。新增 SQLite 原生与 agent 离线导出/重新导入、2049 行完整结果、二进制/生成列、视图排除、取消及文件保护测试和目录协议回归，复用现有 base64 依赖，未引入外部代码或资源，未使用浏览器或操作安装版。


### 2026-12-10 主题与外观偏好页视觉优化

根据用户截图，独立整理设置中心的外观页，拆分工作区主题与查询结果分区。三种主题采用带工作区缩略图的等宽选择卡，自动模式显示浅/深双预览，使用既有 Theme 令牌和审核 SVG、无新图像素材；以固定边框、图标与勾选明确选择和焦点。结果上限仍保留原三档，以数字和用途说明展示，并显示真实当前上限，兼容自定义值；补充查询加载与完整导出的范围说明。增加卡片键盘导航、确认与窄宽换行，保留原有设置持久化和多工作区主题同步。渲染与缩略图拆为小模块，未引入新框架、第三方代码或资源，未使用浏览器或操作安装版。


### 2026-12-10 界面字号与字重调整

依据用户给出的两行步进器样式，在主题与外观页增加字号和字重的减/值/加控制及预览：默认 13 与 400，字号 10–18、字重 300–700，边界禁用、支持键盘与自动保存。新增应用层偏好读取/归一化接口，沿用后台合并写入与启动恢复。界面固定文字样式机械接入 UI 线程字体快照，按基准缩放尺寸并保留强调层级，刷新窗口使缓存视图同步；终端正文继续使用会话字号和 ANSI 样式。修正笔记换行缓存未包含字重的失效条件，添加配置持久化、边界、默认基线及字体缩放/层级测试。沿用现有 GPUI、字体和图标，无新增第三方代码或资源，未使用浏览器，未操作安装版。

### 2026-12-10 连接、驱动、历史与分组页面统一整理

依据用户截图，连接设置增加真实摘要、草稿/分组入口与路径复制，执行历史增加按当前连接直达入口；驱动页拆分数据源、签名发布与本地安装，数据源选择支持搜索与有界滚动，修正未校验代理被标为可用的展示，保留后台校验、安装与取消流程。分组管理采用居中卡片、就地改名与明确目标的连接移动，继续复用既有 GroupService、历史与草稿服务。渲染拆为小模块，新增驱动状态/搜索测试，沿用既有 GPUI、主题、字体和已审核图标，未引入第三方代码或资源，未使用浏览器或操作安装版。

### 2026-12-10 Note 工作区布局整理

根据用户截图，将笔记分组导航、最近修改列表与编辑区独立排列，宽窗口三栏、窄窗口合并左栏，分别保留滚动空间。笔记卡片突出选中项、标题与摘要，编辑区使用居中纸张、统一标题/标签/工具栏/正文边距，分屏仍占满可用宽度。整理保存状态、次级操作按钮、空状态与分组管理展开区，保留原有笔记服务、加密、自动保存、筛选和 Markdown 行为。新视图拆为小模块，沿用既有 GPUI、主题、字体与审核图标，无新增第三方代码或资源，未使用浏览器或操作安装版。

### 2026-12-10 导出工作台与表级六格式导出

按用户功能参考增加库/表共用的原生 GPUI 导出工作台，视觉沿用项目主题；库导出固定 SQL，表数据支持既有 Excel、CSV、JSON、Markdown、HTML、SQL 编码器，表结构固定 SQL。表树和对象列表复用右键入口，任务包含配置、单份进度、耗时、文件路径、取消及最多 12 条运行期摘要。数据库上下文与 DROP 选项按方言真实控制 SQL 文件，关闭上下文时只转换建表目标及输出命名，不改变读取源或其他 DDL 内容。单表复用已有会话与流式源，保留数据格式的生成列，SQL 插入排除生成列，沿用原子文件保护和取消退出链路。新增离线六格式全量、SQL 回导、选项、取消及文件保护测试，视图拆为小模块；无新增第三方代码、依赖或资源，未使用浏览器、未连接截图中的实际数据库、未操作安装版。

### 2026-12-11 导出工作台宽度与信息密度修正

依据用户实际截图，补齐导出工作台各层可用宽度约束，避免配置分区按内容收缩；配置栏改用分隔线、目标键值行和并排模式，移除多层卡片，保留原有选项及键盘处理。待开始改为导出预览，仅运行后展示统计和进度；最近任务空状态紧凑排列，去除内部执行方式文案，调整标题与主次间距。渲染拆出预览和控制模块，继续使用现有 Rust/GPUI、主题、字体与审核图标，没有引入第三方代码、依赖或资源，未使用浏览器或操作安装版。

### 2026-12-11 修复确认 Replace 后导出仍拒绝同名文件

将原生保存窗口确认的覆盖许可传入库 SQL、表结构与六格式表导出的原子发布链路，默认 API 仍不覆盖同名文件；仅完整写入、同步后替换目标，失败或取消保留旧内容。固定格式导致路径变化时重新显示修正后的原生保存窗口，有效扩展名保留大小写，避免对未确认路径套用替换许可。新增成功覆盖、发布前内容保护、错误与取消回归，沿用既有原子文件实现，无新依赖、第三方代码或资源，未使用浏览器、未连接用户实际数据库或操作安装版。

### 2026-12-11 导出工作台圆角与贴边背景修正

根据用户截图修正内部直角背景遮盖外框圆角：统一弹层/卡片 8px、控件/内嵌背景 6px，贴边页头和左下操作区按 1px 边框内沿设置 7px 圆角，并约束溢出。GPUI 矩形溢出裁切之外显式处理子背景，不修改框架或审核资源；导出和 Replace 业务逻辑保持原样。沿用现有原生 GPUI、主题与图标，无新依赖或外部资源，未使用浏览器或操作安装版。

### 2026-12-11 SQL 导出默认包含数据库上下文

按用户要求，导出工作台的 SQL 格式默认勾选「包含数据库上下文」，按方言能力初始化；不支持的数据库仍禁用。表导出切入 SQL 时使用相同默认值，SQL 模式之间切换保留用户手动选择，非 SQL 继续不包含 SQL 选项。DROP 与覆盖许可默认值保持原样，无新增依赖或资源，未使用浏览器或操作安装版。

### 2026-12-11 Shell 编辑主机回填已保存凭据

根据用户截图，主机编辑表单在后台读取已有密码与私钥口令并以圆点回填，添加独立显示/隐藏按钮；通过现有表单代次屏蔽过期结果，加载期间避免保存/输入与回填冲突。新建、关闭、保存和删除后清理输入并恢复遮盖，继续沿用 HostService 加密存储及留空保留规则。新增视图小模块，复用既有 GPUI、编辑器和主题，无新依赖或资源，不输出实际凭据、不使用浏览器或操作安装版。

### 2026-12-11 修复查询结果滚轮跨轴移动

根据用户结果表截图，查询结果横向外层与纵向行列表分别限制为各自滚动轴，关闭 GPUI 的空轴回退转换，防止纵向滚轮（含行列表到达上下边界时）被转换成横向偏移，也避免横向输入推动行列表。复用表工作台已有轴限制模式，不修改 GPUI、结果虚拟化、数据或列宽，未引入依赖或资源，未使用浏览器或操作安装版。

### 2026-12-11 SQL 侧栏分隔线变细

按用户标注移除侧栏旁额外的 5px 灰色拖动条，视觉仅保留侧栏既有 1px 边框；拖动热区改为跨两栏的透明 8px 覆盖层，沿用宽度调整和偏好保存，避免细线难以拖动。无新依赖或资源，未使用浏览器或操作安装版。

### 2026-12-11 设置中心按公共与 SQL/Shell/Note 分组

根据用户要求，将设置导航按通用、SQL、Shell、Note 归类；查询结果上限移入 SQL，公共外观保留主题与界面字体，共享数据位置由关于页统一展示。Shell 集中已有终端字号、默认程序与重连偏好并提供主机入口，Note 读取已有计数并进入笔记/分组/回收站，不新增占位偏好或改动存储键。按当前工作区定位设置页，检查更新定位公共关于页，保持既有后台持久化、会话与编辑保护。拆出小视图并添加归属/入口回归，复用原生 GPUI、主题及审核图标，无新依赖、第三方代码或资源，未使用浏览器或操作安装版。

### 2026-12-11 合并内容较少的 SQL 设置页

依据用户截图，将 SQL 四个导航入口合为「查询与记录」「连接与驱动」两页；结果上限、草稿与历史相邻展示，连接与分组摘要衔接原驱动管理。将历史说明精简为已有操作入口，分组按钮放入连接摘要，保留所有既有任务、持久化与编辑保护逻辑。更新导航归属回归，不引入依赖、第三方代码或资源，未使用浏览器或操作安装版。

### 2026-12-11 浅色主题改为干净白底

按用户截图要求，将共享浅色主画布改为纯白，侧栏与工具栏采用极浅中性灰，控件底色和分隔线去除蓝灰色调；增加独立工具栏底色令牌以保留层级，深色对应值沿用原工具栏画布色。SQL 编辑区随共享画布变白，Shell/Note 的共享中性色同步，语义高亮与字体保持原样。更新现有配色契约测试，无新依赖、第三方代码或资源，未使用浏览器或操作安装版。

### SQL 表选择与右键菜单

按用户要求，侧栏表树与对象列表单击只选中表，双击打开数据工作台。表右键菜单按查看与查询、复制与导出、维护分组，复用现有图标，并为清空和删除操作保留危险色。沿用现有操作与资源。

### Note 工作区合并侧栏

按用户要求固定为侧栏和正文两栏。分组筛选并入笔记列表上方，管理分组放入列表标题行，回收站和导入归入侧栏底部。复用原有筛选、滚动和笔记操作。

### Note 分组管理弹窗

按用户要求将分组管理移至居中弹窗，复用现有分组编辑与保存逻辑。侧栏与正文保持原有位置，分组列表支持滚动，名称校验在弹窗内显示。

### Note 删除笔记确认弹窗

按用户要求，删除笔记时先打开确认弹窗，显示目标笔记和删除后果。移入回收站与永久删除共用弹窗，确认后才修改数据。复用现有笔记保存逻辑。

### Note 分组管理样式与永久删除

分组弹窗采用带图标和笔记计数的列表行。删除前显示目标分组和受影响的笔记数量，确认后从笔记本移除该组及全部组内笔记，并通过现有加密快照保存。其他分组和笔记独立保留。

### Note 列表紧凑样式

按用户要求，将笔记卡片改为紧凑的两行列表样式。第一行显示标题和日期，第二行显示摘要和分组，并缩小行间距。

### Note 列表改为单行

每条笔记只显示标题、分组和日期。移除列表摘要，标题或分组过长时截断。

### Note 侧栏层级调整

将新建笔记放到侧栏标题旁，管理分组归入分组区。分组滚动区按完整行计算高度，笔记列表保留单行标题、分组和日期，并减少未选中条目的边框。

### 2026-12-11 中英文项目简介与 QQ 社区入口

将仓库首页整理为面向使用者的中文项目简介，新增对应英文版与语言切换，介绍 SQL、Shell、Note、37 类数据源、下载、开发和社区入口；保留许可证、上游署名与验证边界，移除首页过时的 AI 描述。页面结构参考用户指定的 OpenIDEA README（https://github.com/l0ng-ai/openidea/blob/main/README.zh-CN.md），文案依据本仓库重新撰写，未复制其代码或图形资源。QQ 群 1135082583 的二维码原图由用户提供，原样保存至 assets/community；标志沿用既有品牌资源。无新增运行依赖，未使用浏览器测试或操作安装版。

### Note 分隔线支持拖动

侧栏与正文之间、分组与笔记列表之间增加拖动区域。宽度和高度按窗口空间限制，拖动结果保留在当前运行的界面状态中。

### 工作区纵向滚动条

Note 分组区及笔记列表、Shell 主机列表和 SQL 左侧对象树共用纵向滚动条组件。内容溢出时绘制轨道和滑块，支持滚轮、拖动滑块及点击轨道。

四处滚动条的滑块最大高度均为 68 像素。

### Windows 应用启动

为 Windows MSVC 应用嵌入 Common Controls v6 清单，满足 GPUI 的 `TaskDialogIndirect` 导入。发布版采用 Windows GUI 子系统，发布流程校验打包用可执行文件中的清单资源。

### 从表右键新建查询

查询标签使用目标表的连接和数据库，按方言引用表名并预填 `SELECT * FROM`，由用户手动执行。

### 查询工具栏

移除查询工具栏中的编辑连接按钮，连接仍可从连接菜单编辑。

### 对象树表列表加载状态

区分表目录读取失败和成功返回空列表。对象树与对象页展示读取错误，刷新成功后清除旧错误。

### 连接编辑保存冲突

打开已有连接时在后台从工作区读取最新配置修订和对应凭据，不再沿用侧栏缓存。加载完成前阻止测试及保存，关闭或切换表单后丢弃过期加载结果；保留编辑期间发生并发修改时的修订冲突保护。

### 保存后刷新连接对象树

保存连接后同步侧栏使用的配置版本，并重新加载已展开连接的元数据。「保存后展开」继续控制是否主动展开。手动刷新先读取最新配置。数据库列表请求失败时，对象树只显示错误。

### 新建表表单

新建表页使用紧凑工具栏和可直接编辑的字段网格。可在字段与 SQL 预览标签之间切换，保留表定义，并从预览打开查询编辑器。

### SQL 工作区的新建表标签

新建表以独立标签嵌入 SQL 工作区，保留左侧对象树。切换到其他工作标签时保留草稿，较宽窗口显示表名、连接和数据库信息。

### 建表工作区布局

建表标签将表属性、字段操作与网格分层排布。字段网格使用行分隔、可编辑单元格和约束复选框，右侧以紧凑面板显示连接上下文。

### 建表时定义索引和外键

建表草稿增加索引和外键页，支持组合字段、索引方法和引用动作。SQL 预览按方言生成索引和外键 DDL，并验证字段、名称和引用规则；实际目标表和字段的兼容性由数据库确认。

### 修复打开新建表时闪退

建表操作按钮沿用共用控件的悬停样式，避免 GPUI 在首次渲染建表标签时因重复设置样式而终止。

### 新建表复用表设计器

新建表和已有表设计共用字段网格、工具栏、属性页及 SQL 确认流程。新建模式生成建表、索引与约束语句，成功后重新读取结构并转入已有表设计模式。

### 字段类型建议与长度列

新建表和设计表共用类型联想与独立长度列。长度和精度按方言及字段类型启用；保留已有的只读显示宽度或声明。PostgreSQL 表设计读取带有长度和精度的原始类型。

### 切换字段类型时保留手动长度

字段长度区分自动值和手动值。自动值随类型更新，手动值在切换和保存后保留；不支持长度的类型不把保留值写入 SQL。

### 在对象预览或表数据页打开连接表单

新建和编辑连接前先收起对象预览、建表草稿与表数据页，避免连接表单弹层被这些页面遮挡而无法显示。

### PostgreSQL 对象树数据库列表

原生 PostgreSQL 驱动列出服务器上允许连接的非模板数据库，不再只显示当前连接的数据库；展开具体库时仍按库名重新建立连接读取表。

### PostgreSQL 对象页表统计

对象页读取 PostgreSQL 表目录时展示估算行数、物理大小、访问方法和表注释；PostgreSQL 系统目录不记录建表/修改时间与表级排序规则，对应列保持为空。

### 终端选区与滚轮滚动

终端选区改用文档绝对行号记录，滚动后仍锚定原文本；按住拖选时滚轮滚动视口，选区终点随指针所在行动态更新。

### 终端双击选中单词

终端内容双击按词选中，连续字母数字及常见路径/令牌符号（含引号内令牌）作为整体，引号与空白作为分隔。

### 全屏终端滚轮滚动

未开启鼠标上报的备用屏全屏程序（vim / less 等）收到滚轮时按应用光标模式转发上下方向键，让程序自行滚动；开启鼠标上报时仍按协议发送滚轮事件，普通 Shell 继续滚动本地输出历史。

### Note 工作区视觉整理

沿用现有主题令牌重塑笔记工作区：侧栏采用分区间距与圆角卡片式列表（两行标题/分组元数据、选中态边框与计数徽标），分组与回收站/导入按钮统一为图标胶囊控件；右侧以浅色画布衬托居中纸张，顶部保存状态色与带图标次级操作按钮，工具栏使用浅色底带与分段模式切换，底栏字数、更新时间和 Markdown/保存状态使用徽标区分；分组移动面板与按钮悬停态同步调整。未改变笔记数据、自动保存、快捷键与布局逻辑。

### Note 多选与批量操作

笔记列表增加逐行复选框与列表头全选/部分选中状态，选中集合只保留当前视图可见笔记；顶部栏在有多选时显示「已选择 N 篇」及取消选择，并提供批量导出、移动到分组和删除。删除确认区分移入回收站与回收站内永久删除；移动到分组面板显示目标数量并批量更新分组；多篇导出选择文件夹后按安全文件名批量写入并避让重名与已有文件，单篇仍使用另存对话框。未勾选任何笔记时导出、移动到分组、删除操作均禁用并灰显，所有操作只作用于勾选集合；导出、移动、删除均先弹出二次确认弹窗，确认后才执行；确认弹窗统一为图标徽章、目标摘要卡片、说明文字、取消/主操作按钮样式，支持遮罩点击与 Esc 取消。未新增数据字段，导出写入在后台线程执行。

### SuperLink 第九轮发布前 P1 验收

扩展现有 Rust 驱动与原生 GPUI 工作区。Oracle 增加日期时间、布尔与浮点解码，按用户配置设置调用期限。SQL Server 直接在当前会话执行固定事务指令，修正定点小数、Unicode 对象目录和 DSN 加密选项处理。驱动直接使用锁文件中已有的 connection-string 0.2 解析 ADO 参数，避免冲突的证书设置触发 Tiberius panic。可写 Oracle 和 SQL Server 配置复用原有手动事务通道。

新增只读结果快照、显示器布局约束、拖动中断处理和两种数据库的隔离验收入口。数据库镜像仅用于本地验收，不随产品分发。未改动上游源码、图标或许可文件。

### SuperLink 第十轮 RC 发布验收

扩展原生升级助手与存储层，覆盖旧版升级请求的 WAL 合并、原工作区传递、首次启动进程校验、失败回退时数据库和日志文件的保留、工作区结构检查、旧版主题及凭据库并发初始化。沿用原有 SQLite 结构版本和本地加密格式。

复用现有安装包构建逻辑进行临时 macOS 安装、升级、异常退出和重启验证。新增下载清单与入口校验、四种发布目标的清单测试及 Windows 工作区回归任务。未修改上游资源、第三方许可及历史发布记录。

### SuperLink 第十一轮 RC2 故障验收

原生更新库在 macOS、Linux 上通过锁文件中已有的 rustix 1.1.6 调用目录交换和禁止覆盖的改名操作。Windows 沿用文件占用重试。增加工作区快照校验、回退前重新加锁、升级中断恢复和磁盘故障回归。验收从本地五个发布标签读取建表语句，临时构造合成数据，未引入旧版运行时或更改历史发布记录。

终端延迟探测复用现有 Tokio 运行时，按可见页面调度并限制全局连接数。新增本机并发取消和分段 SSH 版本响应测试。没有改动上游资源、第三方源码或许可文件。

### SuperLink 第十二轮 RC3 最终质量验收

复用现有 Rust、SQLite 和 GPUI 实现。工作区恢复按连接选择打开的草稿，增加按连接读取历史的索引并扩充设置快照。草稿与设置共用有序写入队列，失败条目可以重试。文件导出、驱动替换及退出清理增加取消与异常保护。

发布前检查增加目标系统和处理器架构、内置驱动协议和版本一致性、完整驱动名单及拒绝重复记录的验证。新增本地合成工作区压力和原生包验收脚本。未修改第三方源码、上游资源、许可和历史发布记录。

### SuperLink 第十三轮发布冻结验收

复用 Rust 更新客户端的清单验签和文件检查，对最终待发布目录再次验签。打包工具增加 macOS Developer ID、Apple 公证和 Windows SignTool 调用。正式发布工作流要求四个原生环境分别完成隔离安装、历史版本升级、启动失败回退和签名检查。

历史迁移基线为已验签的 SuperLink v0.2.16 四份应用 ZIP，仓库仅记录版本与 SHA-256。验收使用临时解包目录和合成工作区，未收录历史二进制、签名凭据或第三方工具，未修改上游资源、许可或历史发布记录。

### SuperLink 第十四轮 GA 准入专项

发布工具增加 macOS 开发者身份、Apple 公证访问和 Windows 证书存储区预检，使用系统 codesign、notarytool、SignTool 与 PowerShell 验证发布者。Windows 旧安装器的固定摘要来自 v0.2.16 发布资产。隔离安装及回退检查区分全新工作区与旧工作区，长稳检查复用 SQLite 事务负载和 psutil 采样，对同一应用包与桌面进程复核连续性。

本轮未引入新的应用运行时依赖，未收录证书、历史安装器和凭据，未更改上游资源、许可或历史发布记录。

### SuperLink 第十五轮生产发布前审计

增加发布目录、两仓库校验和与远端制品复核。ZIP 检查覆盖 macOS 应用标识、版本、可执行入口和许可证文件。原生执行器检查加入 Windows 系统接口 IsWow64Process2，长稳记录关联同次构建的原生验收文件。使用现有 Rust 清单验签工具和 Python 标准库，未新增应用依赖，未改动第三方资源、许可和历史发布记录。

### SuperLink 第十六轮 GA 阻断项处理

新增无发布权限的原生演练和正式签名演练。使用 SuperLink v0.2.15 已验签清单中的四个 ZIP 摘要及当次 Windows 安装器的发布资产摘要作为 v0.2.16 开发树的演练基线。正式升级基线仍为 v0.2.16。新增公证请求与发行者检查、长稳中途资源统计和本地归档日志复核，复用系统工具与现有依赖。仓库未收录历史安装程序、私钥或凭据，未修改上游资源、许可及历史发布记录。

### SuperLink 本地快速回归

修复 Makefile 自检仍调用已移除 Go 工具的问题。新增 quickcheck 聚合 Rust 工作区和事务示例、发布脚本、工作流及资源检查，在 macOS 上纳入隔离升级故障和极端工作区演练。检查不发布制品，不等待后台长稳任务。未更改第三方源码、上游资源或许可证。

### SuperLink 本地集中验收

新增 macOS 隔离回归入口，复用 Rust 调试驱动，按文件名并发探测驱动身份。同步发布 ZIP 路径约束与更新器，补充安装器格式、工作区隔离和长稳结束条件检查。开发版版本号取自 Rust 工作区。真实业务数据仅在临时目录按原有 UCI 数据集摘要校验后使用。未收录测试数据、镜像或凭据，未修改上游源码、资源及许可证。

### SuperLink 长稳日志复盘

新增 P0 与 GA 日志的只读分析，按桌面进程分段，并在验收示例中分别统计每轮操作和实际休眠耗时。临时 SQLite 工作文件改由父进程负责回收。兼容此前的采样格式，手动停止的记录仍不能用于正式放行。未更改第三方源码、资源或许可证。

### SuperLink 短时吞吐对照

查询与事务的限时操作共用按需启动的计时线程，保留超时中断和操作结束的同步保障。验收示例增加固定 100 轮的本地 SQLite 分段计时、无间隔和仅休眠对照。未改变正式验收节奏，未引入第三方依赖或修改上游资源、源码与许可证。

### SuperLink 吞吐变化时段复核

本地验收新增时间窗口回放，按采样区间累计八个事务阶段的用时和工作进程 CPU 时间。兼容原有记录，保留原有发布准入条件。未引入第三方依赖或改动上游源码、资源与许可证。

### SuperLink SQLite 执行链路短测

复用 SQL 扫描逻辑直接读取编辑器文本，权限检查借用词元片段。SQLite 原生查询在读行时共用语句组的内存预算，关系图按表读取外键，新增临时多表与万行结果对照。文件导入仍校验原始内容摘要。未引入新依赖，未更改上游代码、资源或许可证。

### SuperLink 查询与关系图增量加载

本地 SQLite 只读操作新增限时连接复用和按结构版本刷新的关系图。查询编辑器通过有界队列接收原生驱动和 Rust agent 的分批结果。复用锁文件中已有的 async-channel 2.5.0，改为 UI 直接依赖。新增临时 SQLite 短测和独立服务端流式验收入口。未改动第三方源码、资源、署名或许可证。

### SuperLink 服务端只读连接与关系图

PostgreSQL、MySQL、MariaDB 在原生驱动与随包 Rust agent 中支持独占只读事务及会话重置。沿用现有协议，协商 readerReset 能力，旧驱动仍使用单次会话。关系图在一次目录查询中比较表定义摘要并返回增量，超限或无法校验时重新读取完整目录。新增独立临时服务端短测。复用已有驱动和依赖，未改动第三方源码、资源、署名或许可证。

### SuperLink 独立驱动启动与网络短测

macOS 的独立驱动仅通过进程协议提供服务，链接时隐藏可执行文件的导出符号。驱动文件的 SHA-256 校验直接复用锁文件已有的 ring 0.17.14。PostgreSQL 使用现有客户端的类型化查询接口。三种服务端驱动新增只读目录会话协商、超时重连保护和本地 TCP 网络模拟短测。未修改第三方源码、资源、署名或许可证。

### SuperLink 开发驱动与 MySQL 只读往返

macOS 开发构建默认去除独立驱动的调试及本地符号，支持显式保留。Unix 原生 MySQL 和 MariaDB 将只读事务启动与无参数单条读取合并发送，保留协议级会话重置。使用锁文件已有的 libc 0.2.191 进行非阻塞空闲连接检查。未修改第三方源码、资源、署名或许可证。

### SuperLink 基础 SQL 驱动拆分与预处理往返

新增 superlink-sql-agent 编译目标，复用原有驱动协议、目录、会话和网络实现。PostgreSQL、MySQL、MariaDB、SQLite 分发轻量二进制，其他数据库使用完整驱动。保留原有文件名和逐文件校验，开发及发布均按驱动分组。

rust/vendor/mysql 从 Cargo 锁定的 mysql 28.0.4 源码包导入，来源 blackbeam/rust-mysql-simple 的 31171dde890f361033903e84e78c5f54a499c8d3，源码包 SHA-256 为 ca3de8a73b7c70f76dbcdd4b6abc9b53bbb6c4f7bd6c79d8e8a7ea2157c02487。保留原始 MIT 和 Apache-2.0 许可证、版权声明及现有第三方清单。仅修改 src/conn/mod.rs，增加 Windows 底层 TCP 借用和只读预处理接口。独立保存两条命令的包序号，在确认事务启动和语句准备后才执行参数绑定。压缩协议和超大 SQL 保留串行准备。调用方在出错时销毁会话，成功后执行协议级重置。原始和当前文件摘要记录在 docs/upstream-import.json。

### SuperLink 服务驱动与安全网络短测

服务驱动 superlink-service-agent 复用已有 Rust 协议及连接代码，承接 MongoDB、Redis、消息和 HTTP 服务依赖。扩展数据库驱动继续包含 DuckDB、Oracle、SQL Server 等 SDK。未改动第三方源码及许可证。开发构建对 postgres-protocol 和 curve25519-dalek 启用优化，认证算法和迭代次数保持不变。PostgreSQL 增加显式直接 TLS 协商，独立驱动按会话代次验证请求，SSH 转发启用 TCP_NODELAY。验收工具通过临时 PostgreSQL、MySQL、MariaDB 和 AsyncSSH 服务验证安全连接、隔离和断线恢复。AsyncSSH 和 cryptography 仅用于测试。

### SuperLink 专用 SDK 与 PostgreSQL 读会话清理

DuckDB、Oracle（含 OceanBase Oracle 模式）、SQL Server 和其余扩展数据库使用独立 Rust 构建目标。自定义驱动沿用可在连接时选择协议的完整目标，保持驱动名称和协议不变。

rust/vendor/postgres 保留 crates.io postgres 0.19.14 的源码、Cargo 清单、说明、基准及 MIT 和 Apache-2.0 许可证。上游为 sfackler/rust-postgres 的 e47a75e72af0a31c7e581f3ccf91e17063f3efc6，原始包 SHA-256 为 33ad20e0aa0b24f5a394eab4f78c781d248982b22b25cecc7e3aa46a681605bd。只修改 src/client.rs，增加同步读会话清理方法。通过已有的 futures-util 和 tokio-postgres 依次提交 ROLLBACK 与 DISCARD ALL 两条独立请求，等待两者返回后校验。未改动服务器认证或 TLS。原始和当前文件摘要记录于 docs/upstream-import.json。

### PostgreSQL 只读事务与 DuckDB 本地驱动

rust/vendor/tokio-postgres 来自 crates.io tokio-postgres 0.7.18，sfackler/rust-postgres 提交 f1cb6ec0d5766b136cbd68f3010d64142a5daa66，包 SHA-256 为 a528f7d280f6d5b9cd149635c8705b0dd049754bc67d81d31fa25169a93809d3。保留源码、README、MIT 与 Apache-2.0 许可证，清单移除未导入的外部测试和基准入口。src/client.rs、src/query.rs 增加单个 Sync 内的只读启动及查询、命令校验与列描述访问。rust/vendor/postgres 的 src/client.rs 和 src/row_iter.rs 增加同步接口和本地连接事件轮询。摘要见 docs/upstream-import.json。DuckDB 专用入口裁剪无关协议并配置文件只读打开，沿用原始 SDK。

### Shell 交互和回环验证

本轮只调整 SuperLink 自有终端、GPUI 事件分发和本地 SSH 回环测试服务。复用现有 russh 分离的读写通道、Tokio 取消信号和 async-channel 有界事件队列。回环服务仅对使用直接数据回调的终端释放重复接收端，SFTP 保留原有接收端。没有修改第三方源码、许可证或图标。

### Note 增量存储、恢复与原生交互

SuperLink 自有 Note 模块沿用本地密钥库、SQLite 修订号和 GPUI。正文与索引分别加密，支持读取旧快照、按篇加载、历史版本、恢复草稿和工作区加密备份。编辑器沿用现有 Markdown 映射和撤销状态，预览通过 pulldown-cmark 的源码偏移处理任务清单，使用 regex 为代码块标色。列表改用 GPUI 可见行渲染。原生检查使用独立临时工作区。没有改动上游源码、图标及许可文件。

使用方法、存储格式变更和恢复限制见 [Note 工作区](docs/note-workspace.md)。

Note 跨设备备份使用 RustCrypto 的 argon2（Argon2id）和 aes-gcm（AES-256-GCM），通过 getrandom 生成随机盐与 nonce，使用 zeroize 处理派生密钥和临时口令副本。索引、会话及备份使用 zstd 压缩并限制解压长度。批量正文沿用本地密钥库加密，密文由现有 SQLite 存储事务管理。依赖版本见 rust/Cargo.lock，未修改这些上游库的源码或许可。

### Note 索引增量发布与长文预览

SuperLink 自有代码复用 sha2 校验内存缓存对应的本机密钥标识与索引密文指纹，使用既有加密存储发布有界增量索引和草稿。分页继续使用 pulldown-cmark 及 GPUI，测试交换文件只包含合成数据。未修改这些依赖的源码、图标或许可。

### Note 本机索引与连续预览

SuperLink 将桌面端的笔记服务拆入独立的 `superlink-notes`，供原生客户端与多平台验收共用。本机 v4 索引由项目自行编解码，沿用现有压缩和加密实现，未改变跨设备备份格式。连续预览使用 GPUI 的可变高度列表和 pulldown-cmark，未修改上游源码、资源或许可。

### Windows DuckDB 链接

集成 DuckDB 1.4.5 的 Windows x64 独立驱动和通用驱动通过 SuperLink 构建脚本显式链接 Windows SDK 的 Restart Manager 导入库。未修改 DuckDB 源码、上游授权或 Windows ARM64 的驱动范围。
