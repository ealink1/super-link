# SuperLink 第七轮 Beta 验收

2026-12-18 在 macOS arm64 开发构建上执行。数据库用例经过应用查询服务和实际驱动，原生窗口使用单独的临时工作区。本轮使用合成数据，上一轮的真实零售数据回归见 [数据库工作区回归清单](2026-12-18-database-quality.md)。

## 结果与复验依据

| 范围 | 操作与观察 |
| --- | --- |
| SQLite 大表 | 建立 1,000 万行销售表，包含中文、空值、负数。核对总行数、主键和、最后一行，验证 10 万行上限和宽行提前截断。 |
| CSV | 首次导出触发原有的 500 万行限制。将 CSV 上限独立调整为 1,000 万行，保留 8 GiB 文件和 1 MiB 字段限制。中途取消保留原文件，完成后逐行核对全部主键和数量，并检查文件结束位置。 |
| SQLite 跨文件同步 | 抽取 100 万行，执行预览、写入和复核，再预览得到零新增、零更新。目标库完整性检查通过。 |
| DuckDB、ClickHouse 24.8 | DuckDB 创建 100 万行表，ClickHouse 查询 1,000 万行数字序列。分别检查全量计数和只展示 100 行时的截断状态。 |
| PostgreSQL 16 | 注入延迟，连续三次在事务写入后断开连接。旧会话失效，新连接查不到未提交行。再开事务提交成功，仅保留一行。 |
| Redis 7 | 中文值和含冒号键名往返通过。反复断开和静默丢弃流量，短超时请求在 5 秒内结束。恢复后核对故障期间的写入未执行。另一次在服务端自增成功后丢弃回执，客户端提示执行结果未确认，重连后计数为 1。 |
| MongoDB 7 | 命中 600 条时展示 100 条并提示部分结果。显式限制 100 条时不误报。单批 12 条、多批读取 600 条和聚合 600 条均通过。 |
| Qdrant 1.13.4 | 创建集合、写入、向量检索和滚动读取通过。断网后连接检测失败，恢复后成功。 |

SQLite 场景从建表到 CSV 校验完成累计 68.43 秒，100 万行同步及复核用时 81.40 秒，整个场景用时 151.47 秒。单次开发构建的计时仅供复现对照。验收主进程峰值常驻内存约 60.5 MiB，未汇总驱动子进程或桌面应用内存。

## 原生窗口复验

在 1280 × 800 的 macOS 窗口使用三条临时 SQLite 连接，每库 10,001 条订单。

1. 用 Cmd+N 新建查询，执行 `SELECT * FROM orders`。Cmd+Enter 返回 5,000 行，结果栏显示“仅部分结果”。改查 `SELECT COUNT(*) FROM orders` 得到 10,001，提示消失。
2. 重新打开同一工作区，检查草稿恢复。用 Cmd+K 进入连接监控，筛选“销售 2”，详情和检测目标应同步，Enter 检测当前连接。
3. 清空筛选，用方向键选择，Shift+Enter 检测列表，三条连接均成功。输入无匹配文本后不可操作隐藏连接，Esc 关闭并返回原先聚焦的编辑器。

以上键盘路径已实测。鼠标自动化未能可靠定位控件，鼠标翻页回顶、拖拽及多屏切换仍需单独验收。最终的 0 ms 峰值显示修正已编译，未单独重做视觉复验。未使用浏览器。

## 本地复跑

在仓库根目录运行。第一步会更新并重启仓库开发版，默认使用独立的 `bin/dev/data`。数据库场景使用临时目录和回环端口。服务端用例需要可用的本地 Docker，首次运行可提前拉取脚本中列出的镜像。

```sh
python3 tools/dev_run.py
cargo build --locked --manifest-path rust/Cargo.toml -p superlink-app --example database_acceptance
python3 tools/beta_acceptance.py scale
for engine in duckdb postgres redis mongodb clickhouse qdrant; do
  python3 tools/beta_acceptance.py "$engine" || exit 1
done
```

故障代理对每个方向的转发块增加 80 ms 延迟，或关闭连接、静默丢弃数据、仅丢弃一次 Redis 整数回执。恢复后通过新请求校验数据库状态。故障范围仅限本地验收连接。原生测试数据可用 `SUPERLINK_DRIVERS_DIR="$PWD/bin/drivers" rust/target/debug/examples/database_acceptance workspace "$TMPDIR/superlink-beta-workspace"` 生成，目标必须是尚不存在的绝对路径。

## 验收边界

六个相关 Rust 包共 532 项测试通过，包含标记为忽略的集成测试。严格 Clippy、架构检查和开发构建通过。尚未覆盖 Oracle、SQL Server 实例、真实广域网与 SSH 隧道故障、连续 8 至 24 小时运行，以及其他操作系统的窗口交互。向量库的在线探测实测仅覆盖 Qdrant。
