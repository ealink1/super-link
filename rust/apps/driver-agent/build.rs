fn main() {
    let bin = std::env::var("CARGO_PKG_NAME").unwrap();
    println!("cargo:rustc-check-cfg=cfg(core_agent)");
    println!("cargo:rustc-check-cfg=cfg(service_agent)");
    if bin == "superlink-service-agent" {
        println!("cargo:rustc-cfg=service_agent");
    }
    println!("cargo:rustc-check-cfg=cfg(duck_only)");
    if bin == "superlink-duckdb-agent" {
        println!("cargo:rustc-cfg=duck_only");
    }
    // The custom protocol selects its SDK at connect time. Named agents
    // compile just their own backend, even in a unified workspace build.
    for name in ["oracle", "sqlserver", "duckdb", "extended"] {
        println!("cargo:rustc-check-cfg=cfg({name}_sdk)");
        if bin == "superlink-driver-agent" || bin == format!("superlink-{name}-agent") {
            println!("cargo:rustc-cfg={name}_sdk");
            // DuckDB's bundled Windows filesystem calls Restart Manager to
            // identify file locks. The ARM64 agent has no bundled engine.
            if name == "duckdb"
                && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
                && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("aarch64")
            {
                println!("cargo:rustc-link-lib=dylib=rstrtmgr");
            }
        }
    }
    if matches!(
        bin.as_str(),
        "superlink-sql-agent" | "superlink-service-agent"
    ) {
        println!("cargo:rustc-cfg=core_agent");
    }
    // The agent is a standalone executable. All clients use stdin/stdout,
    // never dynamic symbol lookup. Avoid dyld resolving the embedded SDKs'
    // exported C++ symbols on every launch.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Local and debug symbols dominate __LINKEDIT in development.
        // Keep an opt-in path for source-level agent debugging.
        println!("cargo:rerun-if-env-changed=SUPERLINK_AGENT_KEEP_SYMBOLS");
        if std::env::var("PROFILE").as_deref() == Ok("debug")
            && std::env::var_os("SUPERLINK_AGENT_KEEP_SYMBOLS").is_none()
        {
            println!("cargo:rustc-link-arg-bin={bin}=-Wl,-S,-x");
        }
        println!("cargo:rustc-link-arg-bin={bin}=-Wl,-no_exported_symbols");
    }
}
