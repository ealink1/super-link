.PHONY: agents build-agents run test vet selfcheck quickcheck local-acceptance release-tests native-check rust-test live-pg live-mysql

# 驱动 agent：SQLite 随包构建，其余按需
build-agents:
	python3 tools/build.py --skip-app
agents:
	python3 tools/build.py --all-drivers --skip-app

# 使用独立开发工作区，与已安装版同时运行。
run:
	python3 tools/dev_run.py

test: vet rust-test release-tests

rust-test:
	cargo test --locked --manifest-path rust/Cargo.toml --workspace
	cargo test --locked --manifest-path rust/Cargo.toml -p superlink-app --example database_acceptance

vet:
	cargo fmt --manifest-path rust/Cargo.toml --all -- --check
	cargo clippy --locked --manifest-path rust/Cargo.toml --workspace --all-targets --no-deps

release-tests:
	python3 -m unittest discover -s tools -p 'test_*.py'
	actionlint .github/workflows/*.yml

# 真实 PG/Kingbase 冒烟：SUPERLINK_TEST_PG_KIND=kingbase SUPERLINK_TEST_PG_PASSWORD=... make live-pg
live-pg:
	cd rust && SUPERLINK_TEST_PG=1 cargo test -p superlink-drivers passes_the_battery -- --nocapture

# 真实 MySQL 冒烟：SUPERLINK_TEST_MYSQL_PASSWORD=... make live-mysql
live-mysql:
	cd rust && SUPERLINK_TEST_MYSQL=1 cargo test -p superlink-drivers passes_the_battery_on_a_live_mysql_server -- --nocapture

selfcheck: test
	python3 tools/check-architecture.py
	python3 tools/verify-upstream.py
	python3 tools/verify-ui-assets.py
	python3 tools/verify-shell-assets.py

# macOS 原生检查使用临时工作区，不会替换安装版或重启长稳进程。
native-check:
	cargo build --locked --manifest-path rust/Cargo.toml -p superlink -p superlink-update-helper
	python3 tools/rc2_acceptance.py --faults-only rust/target/debug/update-helper
	python3 tools/rc3_workspace.py

quickcheck: selfcheck
ifeq ($(shell uname -s),Darwin)
quickcheck: native-check
endif

# 本机深度验收不发布、不写入安装版、不会启动或等待八小时长稳。
local-acceptance: selfcheck
	python3 tools/local_acceptance.py
