# Upstream provenance

SuperLink is a Rust + GPUI desktop application. Application services, drivers,
SSH/SFTP, update helper and asset tools are implemented in Rust. This branch has
no Go source files, Go modules, Go compiler requirement or Go child process.
SQLite and DuckDB use their bundled native database engines through Rust crates;
OS frameworks and Cargo dependencies retain their own licenses.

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

按用户提供的 GoNavi 截图和已安装原生应用的只读界面观察，独立实现 Rust/GPUI
SQL 工作区：连接树常驻及类型分组、多表标签、可调整列宽的滚动网格、底部分页、
字段类型、JSON 预览、单元格完整值查看/复制与暂存变更保护。
未复制 GoNavi 代码、图标或打包资源；继续复用现有已归档资源与 SQL 安全构造器。

### SQL 表分类补充

继续基于用户截图及 GoNavi 原生只读界面观察，独立实现列/索引/外键/触发器分类与
右侧结构浏览联动、数据库范围已存查询与行数标注。分类复用既有已归档 SVG，未新增
GoNavi 代码或二进制资源；外键和触发器编辑未声称已迁移。

### 2026-11-03 可编辑字段设计器

按用户提供的 GoNavi 字段设计器截图及已安装原生界面的只读观察，独立实现 Rust/GPUI
字段草稿、类型候选、字段属性、多选、增删/插入/排序、字段复制粘贴、目标表复制与表备注。
新增纯 SQL 变更计划与应用层完整元数据回读、保存前冲突检查。MySQL 字段变更合为一条
ALTER TABLE，字段改名/排序保留已有复合主键顺序；提交时仅规范当前连接的字符串转义模式。
修正原有 MySQL DDL COMMENT/DEFAULT 使用 CONVERT 表达式导致的语法错误；查询过滤字面量
编码保持不变。无 GoNavi 源代码、图标或打包资源引入。

### 2026-11-03 表格横向滚动条

按用户标注的 GoNavi 底部滚动条独立实现常驻轨道、比例滑块、拖动和轨道定位，复用表头与数据
共同的 ScrollHandle。补齐 SQL 工作区/滚动容器宽度约束，防止宽表撑开外层导致滚动范围为零；
纵向区限制滚动轴并显式转发横向滚轮/Shift 滚轮。未引入 GoNavi 源代码或资源。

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

### 2026-12-10 Shell 终端滚轮事件修复

修复终端对每次触控板增量单独取整导致小幅滚动丢失，以及全屏应用开启鼠标上报后仍收到方向键的问题。VT 模型记录 1000/1002/1003 鼠标跟踪与 1006 SGR 编码模式，滚轮优先按应用协议发送带单元格位置及修饰键的上下滚动事件；普通 Shell 继续滚动本地输出历史；按用户要求彻底移除滚轮转方向键，未开启鼠标跟踪且无本地历史的备用屏不向输入队列发送内容，历史输入仅由键盘上下键触发。累计小数行，手势开始、方向或处理目标改变时丢弃旧余量，单次事件工作量有界，历史到达边缘时不重复刷新。增加协议模式开关/复位、坐标边界、慢速触控板、模式切换及历史行内容回归测试。沿用现有 Rust/GPUI 与 vte，未新增第三方代码或资源，未使用浏览器。
