//! Two streaming passes. Verify each decoded chunk before passing it to the
//! executor, so changes after preflight cannot introduce unreviewed SQL.
use super::*;
use crate::import::decode::DecodingReader;
use flate2::read::MultiGzDecoder;
use std::{fs::File, path::Path};

const CHUNK: usize = 64 << 10;
const MAX_BYTES: u64 = 16 << 30;

#[derive(Default)]
pub struct Manifest {
    chunks: Vec<[u8; 32]>,
    pub bytes: u64,
}

struct VerifiedReader<'a> {
    input: Box<dyn Read>,
    limit: u64,
    manifest: &'a mut Manifest,
    expected: Option<&'a Manifest>,
    progress: &'a mut dyn FnMut(u64),
}

impl Read for VerifiedReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        let mut n = 0;
        while n < output.len() {
            let len = self.input.read(&mut output[n..])?;
            if len == 0 {
                break;
            }
            n += len;
        }
        let index = self.manifest.chunks.len();
        self.manifest.bytes += n as u64;
        if self.manifest.bytes > self.limit {
            return Err(io::Error::other("SQL 文件解压后超过 16 GiB 或压缩比过高"));
        }
        if n == 0 {
            if self
                .expected
                .is_some_and(|m| m.bytes != self.manifest.bytes)
            {
                return Err(io::Error::other("SQL 文件已变更"));
            }
            return Ok(0);
        }
        let hash: [u8; 32] = Sha256::digest(&output[..n]).into();
        if self
            .expected
            .is_some_and(|m| m.chunks.get(index) != Some(&hash))
        {
            return Err(io::Error::other("SQL 文件已变更，请重新预检"));
        }
        self.manifest.chunks.push(hash);
        (self.progress)(self.manifest.bytes);
        Ok(n)
    }
}

pub fn read_script(
    cancel: &dyn Cancellation,
    path: &Path,
    dialect: &str,
    expected: Option<&Manifest>,
    mut progress: impl FnMut(u64),
    consume: impl FnMut(&str, u64) -> Result<()>,
) -> Result<Manifest> {
    check(cancel)?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let gzip = name.ends_with(".sql.gz");
    if !gzip && !name.ends_with(".sql") {
        return Err(FileError::invalid("请选择 .sql 或 .sql.gz 文件"));
    }
    let meta = path.metadata()?;
    if !meta.is_file() {
        return Err(FileError::invalid("请选择普通 SQL 文件"));
    }
    let file = File::open(path)?;
    let raw: Box<dyn Read> = if gzip {
        Box::new(MultiGzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let mut reader = BufReader::with_capacity(CHUNK, raw);
    let prefix = reader.fill_buf()?;
    let encoding = if prefix.starts_with(&[255, 254]) {
        encoding_rs::UTF_16LE
    } else if prefix.starts_with(&[254, 255]) {
        encoding_rs::UTF_16BE
    } else {
        encoding_rs::UTF_8
    };
    if prefix.starts_with(&[0xef, 0xbb, 0xbf]) {
        reader.consume(3);
    } else if encoding != encoding_rs::UTF_8 {
        reader.consume(2);
    }
    let mut manifest = Manifest::default();
    let verified = VerifiedReader {
        input: Box::new(DecodingReader::new(reader, encoding)),
        limit: if gzip {
            MAX_BYTES.min(meta.len().saturating_mul(1000))
        } else {
            MAX_BYTES
        },
        manifest: &mut manifest,
        expected,
        progress: &mut progress,
    };
    let source = Source {
        reader: BufReader::with_capacity(CHUNK, verified),
        hasher: None,
        offset: 0,
    };
    scan(cancel, source, dialect, true, consume)?;
    Ok(manifest)
}

pub(super) fn directive(statement: &[u8]) -> Result<Option<Vec<u8>>> {
    let line = statement.trim_ascii();
    if !line
        .get(..9)
        .is_some_and(|w| w.eq_ignore_ascii_case(b"delimiter"))
        || !line.get(9).is_some_and(u8::is_ascii_whitespace)
    {
        return Ok(None);
    }
    let delimiter = line[9..].trim_ascii();
    if delimiter.is_empty() || delimiter.len() > 32 || delimiter.iter().any(u8::is_ascii_whitespace)
    {
        return Err(FileError::invalid("无效的 DELIMITER 指令"));
    }
    Ok(Some(delimiter.to_vec()))
}

pub(super) fn sqlite_trigger(sql: &[u8]) -> bool {
    let mut words = sql.split(u8::is_ascii_whitespace).filter(|s| !s.is_empty());
    if !words
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case(b"CREATE"))
    {
        return false;
    }
    let mut kind = words.next().unwrap_or_default();
    if kind.eq_ignore_ascii_case(b"TEMP") || kind.eq_ignore_ascii_case(b"TEMPORARY") {
        kind = words.next().unwrap_or_default();
    }
    kind.eq_ignore_ascii_case(b"TRIGGER")
}
