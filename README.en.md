<p align="center">
  <img src="assets/branding/superlink-rounded.png" width="100" alt="SuperLink logo" />
</p>

<h1 align="center">SuperLink</h1>

<p align="center"><strong>Databases, terminals, and notes. One native workspace.</strong></p>

<p align="center"><a href="README.md">简体中文</a> · English</p>

<p align="center">
  <a href="https://github.com/ealink1/super-link/releases">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#data-sources">Data sources</a> ·
  <a href="#development">Development</a> ·
  <a href="#community">QQ community</a>
</p>

SuperLink is a native desktop tool built with **Rust + GPUI**, bringing database management, SSH terminals, and Markdown notes into one application. Query data, connect to servers, and document your troubleshooting across three workspaces: SQL, Shell, and Note.

The project provides 37 data source entries spanning relational databases, caches, document and vector databases, messaging, and configuration services. The application and drivers are implemented in Rust, with no Go runtime or build toolchain required. SQLite and DuckDB use their native database engines.

## Features

| Workspace | What you can do |
| --- | --- |
| **SQL · Database workbench** | Organize connections and groups; browse databases, schemas, and objects; write and run SQL; inspect multiple statement results, parameters, logs, and query history; save query drafts. |
| **Table data and structure** | Filter, sort, and page through records; stage inserts, updates, and deletes, then preview SQL before applying changes; inspect DDL and edit fields, indexes, and other structures where supported by the driver. |
| **Import and export** | Preview and import CSV, TSV, JSON, and XLSX; export Excel, CSV, JSON, Markdown, HTML, and SQL, or create database SQL dumps, with progress and cancellation. |
| **Shell · Terminals and servers** | Work with local terminals and multiple SSH sessions; manage hosts and credentials; browse and transfer files over SFTP; monitor remote resources and processes. |
| **Note · Markdown notes** | Organize up to 10,000 notes with groups and tags. Write in split view, resume after restart, recover drafts and versions, import and export Markdown, and move encrypted backups between devices. |
| **Appearance and connection protection** | Switch between light and dark themes and adjust fonts; store credentials encrypted, verify SSH host fingerprints, and use read-only or write protection for supported operations. |

Available operations depend on each source's protocol, SQL dialect, and driver capabilities. SQL, transactions, and schema editing are not uniform across all entries.

## Data sources

| Category | Data source entries |
| --- | --- |
| MySQL and compatible services | MySQL, MariaDB, GoldenDB, DiRoS, StarRocks, Sphinx, OceanBase (MySQL mode) |
| PostgreSQL and related services | PostgreSQL, Kingbase, Vastbase, openGauss, GaussDB, HighGo |
| Other relational and analytical databases | Oracle, SQL Server, SQLite, DuckDB, Dameng, IRIS, Caché, ClickHouse, Trino |
| Time-series databases | TDengine, IoTDB |
| Cache, documents, and search | Redis, MongoDB, Elasticsearch |
| Vector databases | Qdrant, Chroma, Milvus |
| Messaging and configuration | Kafka, MQTT, RabbitMQ, Pulsar, RocketMQ, Nacos |
| Custom connections | Map to a selected supported SQL protocol |

OceanBase Oracle mode also has a dedicated protocol adapter. See the [driver migration inventory](docs/plans/2026-11-02-pure-rust-drivers.md) for implementation details, authentication differences, and integration limits.

## Download and use

Download SuperLink from [GitHub Releases](https://github.com/ealink1/super-link/releases). Choose a package offered by that release for your operating system and processor architecture.

Current release targets are **macOS and Windows**. Native builds and execution have been verified on macOS in this repository; native Windows acceptance testing remains pending. A Linux desktop release is not yet available.

SuperLink is under active development. SQLite and DuckDB have been tested with their actual engines. Remote data sources and SSH/SFTP still require verification against the relevant service versions and deployment combinations. See the [feature checklist](docs/plans/2026-11-02-fyne-parity.md) and [native QA record](design-qa.md) for implementation and verification details.

## Community

Share your experience, report problems, and suggest improvements.

- **QQ group: 1135082583.** Scan the QR code below with the QQ mobile app to join.
- **Bug reports and feature requests:** [GitHub Issues](https://github.com/ealink1/super-link/issues). Include your operating system, application version, and reproduction steps. Remove passwords, tokens, connection strings, and business data before posting.

<p align="center">
  <img src="assets/community/qq-group-1135082583.png" width="238" alt="SuperLink QQ community QR code, group 1135082583" />
  <br />
  <strong>SuperLink QQ community · 1135082583</strong>
</p>

## Development

You need Rust stable (minimum Rust 1.89), Python 3, and native build tools for your platform. Driver builds also require a C/C++ toolchain and protoc. See the [Rust development guide](rust/README.md) for macOS setup and the crate layout.

```sh
# Run workspace tests
cargo test --manifest-path rust/Cargo.toml --workspace

# Run fast regression, release tooling and workflow checks
make -k -j 3 quickcheck

# macOS drivers, 10 million rows, workspace recovery and temporary installation
make -k -j 3 local-acceptance

# Build all data source drivers
python3 tools/build.py --all-drivers --skip-app

# Build and start or restart the repository development app
python3 tools/dev_run.py

# Package a release for the current platform
python3 tools/build.py --package
```

The regression targets require Python 3.11 or newer, Rustfmt, Clippy and actionlint. On macOS, install psutil and use a non-root desktop session. The extended checks use historical Git tags and temporary directories. They run independently of external databases and the eight-hour soak.

`make run` and the development launcher use a separate `bin/dev/data` workspace by default and can run alongside the installed version. The launcher only manages development artifacts and processes inside the repository.

To explicitly use the installed version's data directory, run `python3 tools/dev_run.py --shared-data`. Only one application process can open a given data directory at a time.

Further reading (currently in Chinese):

- [Rust rewrite design](docs/plans/2026-10-27-rust-gpui-rewrite.md)
- [Driver implementations and verification limits](docs/plans/2026-11-02-pure-rust-drivers.md)
- [Feature implementation and acceptance records](docs/plans/2026-11-02-fyne-parity.md)
- [Upstream provenance and change log](UPSTREAM.md)

`docs/archive/go-app/` preserves historical designs, screenshots, and QA records for the original Go/Fyne version. The current source, build, and runtime use Rust.

## License and acknowledgments

SuperLink is licensed under the [Apache License 2.0](LICENSE). See the files below for the original licenses and credits for drivers, icons, fonts, and other third-party resources.

See [NOTICE](NOTICE), [UPSTREAM.md](UPSTREAM.md), and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for details.
