use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn request(kind: &str, message: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_superlink-service-agent"))
        .args(["--driver", kind])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{message}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn service_protocol_identity() {
    for kind in [
        "redis",
        "nacos",
        "chroma",
        "qdrant",
        "milvus",
        "rocketmq",
        "mqtt",
        "kafka",
        "rabbitmq",
        "pulsar",
        "mongodb",
        "tdengine",
        "elasticsearch",
        "trino",
    ] {
        let frame = request(kind, json!({"method":"metadata","id":1}));
        assert_eq!(frame["data"]["driverType"], kind);
        assert_eq!(frame["data"]["protocolSchema"], "json-lines-v3-rust");
        assert_eq!(frame["data"]["implementation"], "rust");
    }
}

#[test]
fn kafka_rejects_unsupported_tunnel() {
    let value = request(
        "kafka",
        json!({"method":"connect","id":1,"config":{"type":"kafka","host":"127.0.0.1","port":1,"useSSH":true,"ssh":{}}}),
    );
    assert_eq!(value["success"], false);
    assert!(value["error"].as_str().unwrap().contains("动态节点"));
}
