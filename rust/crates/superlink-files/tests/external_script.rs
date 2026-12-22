use flate2::{Compression, write::GzEncoder};
use std::{fs, io::Write};
use superlink_files::{NeverCancelled, sql_stream::external::read_script};

fn parse(bytes: &[u8], dialect: &str, filename: &str) -> Result<Vec<String>, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(filename);
    fs::write(&path, bytes).unwrap();
    let mut out = vec![];
    let manifest = read_script(
        &NeverCancelled,
        &path,
        dialect,
        None,
        |_| {},
        |sql, _| {
            out.push(sql.to_owned());
            Ok(())
        },
    )
    .map_err(|e| e.to_string())?;
    read_script(
        &NeverCancelled,
        &path,
        dialect,
        Some(&manifest),
        |_| {},
        |_, _| Ok(()),
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}

#[test]
fn mysql_procedure_conditional_comment_and_delimiters() {
    let sql = "-- backup\nDELIMITER $$\nCREATE PROCEDURE p() BEGIN SELECT 'a;$$'; SELECT 2; END$$\nDELIMITER ;\n/*!40101 SET NAMES utf8mb4 */; SELECT 3;";
    assert_eq!(
        parse(sql.as_bytes(), "mysql", "input.sql").unwrap(),
        [
            "CREATE PROCEDURE p() BEGIN SELECT 'a;$$'; SELECT 2; END",
            "/*!40101 SET NAMES utf8mb4 */",
            "SELECT 3"
        ]
    );
    for sql in [
        "DELIMITER //\nSELECT 1;",
        "/*!40101 SET NAMES utf8mb4",
        "SELECT 'oops",
    ] {
        assert!(parse(sql.as_bytes(), "mysql", "input.sql").is_err());
    }
}

#[test]
fn bom_gzip_and_utf16_are_lossless() {
    let text = "SELECT '中文😀'; SELECT 2;";
    for little in [true, false] {
        let utf16: Vec<u8> = std::iter::once(0xfeff)
            .chain(text.encode_utf16())
            .flat_map(|v| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            })
            .collect();
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        gzip.write_all(&utf16).unwrap();
        let compressed = gzip.finish().unwrap();
        assert_eq!(
            parse(&compressed, "sqlite", "backup.SQL.GZ").unwrap(),
            ["SELECT '中文😀'", "SELECT 2"]
        );
        assert!(
            parse(
                &compressed[..compressed.len() - 3],
                "sqlite",
                "truncated.sql.gz"
            )
            .is_err()
        );
    }
    assert_eq!(
        parse(format!("\u{feff}{text}").as_bytes(), "sqlite", "a.sql")
            .unwrap()
            .len(),
        2
    );
    assert!(parse(&[0xff, 0xff], "mysql", "bad.sql").is_err());
}

#[test]
fn sqlserver_batches_and_postgres_function() {
    assert_eq!(
        parse(b"SELECT 'GO'\r\nGO\r\nSELECT 2\nGO", "sqlserver", "a.sql").unwrap(),
        ["SELECT 'GO'", "SELECT 2"]
    );
    assert_eq!(
        parse(
            b"DO $tag$ BEGIN PERFORM 42; END $tag$; SELECT 2;",
            "postgres",
            "a.sql"
        )
        .unwrap()
        .len(),
        2
    );
}

#[test]
fn sqlite_trigger_and_cross_chunk_tokens_stay_intact() {
    let script=b"CREATE TRIGGER t AFTER INSERT ON x BEGIN UPDATE y SET id=1; UPDATE z SET id=2; END; SELECT 3;";
    assert_eq!(parse(script, "sqlite", "triggers.sql").unwrap().len(), 2);
    let pg = format!(
        "{}$tag$ SELECT 1; {} $tag$; SELECT 2;",
        " ".repeat(65534),
        " ".repeat(65518)
    );
    assert_eq!(parse(pg.as_bytes(), "postgres", "pg.sql").unwrap().len(), 2);
    let mysql = format!("{}/*!40101 SET NAMES utf8mb4 */;", " ".repeat(65534));
    assert_eq!(
        parse(mysql.as_bytes(), "mysql", "mysql.sql").unwrap().len(),
        1
    );
}
