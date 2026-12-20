//! Authenticated backup envelopes. Local v1 files remain readable. Portable v1
//! fixes the KDF parameters in the format version, never in untrusted metadata.
use super::*;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::AeadInPlace};
use argon2::{Algorithm, Argon2, Params, Version};
use std::{
    io::{Read, Write},
    path::Path,
};
use superlink_domain::note::MAX_NOTEBOOK_BYTES;
use zeroize::Zeroizing;

const PORTABLE: &[u8] = b"SLNOTES-PASS\x01";
const PACKED: &[u8] = b"SLZ\x01";
const MAX_RECORD: usize = MAX_NOTEBOOK_BYTES + (16 << 20);
const HEADER: usize = PORTABLE.len() + 16 + 12;
const MAX_FILE: usize = MAX_NOTEBOOK_BYTES + 128;

// Only compressed records are tagged. Older JSON and binary indexes pass through.
pub(super) fn pack(raw: Vec<u8>) -> NotebookResult<Vec<u8>> {
    if raw.len() > MAX_RECORD {
        return Err(NotebookError::Corrupt);
    }
    if raw.len() < 4096 {
        return Ok(raw);
    }
    let compressed = zstd::bulk::compress(&raw, 1).map_err(|_| NotebookError::Corrupt)?;
    if compressed.len() + 8 >= raw.len() {
        return Ok(raw);
    }
    let mut out = Vec::with_capacity(compressed.len() + 8);
    out.extend_from_slice(PACKED);
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}
pub(super) fn unpack(raw: Vec<u8>, max: usize) -> NotebookResult<Vec<u8>> {
    if raw.len() > max.min(MAX_RECORD) {
        return Err(NotebookError::Corrupt);
    }
    if !raw.starts_with(PACKED) {
        return Ok(raw);
    }
    let len = u32::from_le_bytes(
        raw.get(4..8)
            .ok_or(NotebookError::Corrupt)?
            .try_into()
            .unwrap(),
    ) as usize;
    if len > max.min(MAX_RECORD) {
        return Err(NotebookError::Corrupt);
    }
    let bytes = zstd::bulk::decompress(&raw[8..], len).map_err(|_| NotebookError::Corrupt)?;
    if bytes.len() != len {
        return Err(NotebookError::Corrupt);
    }
    Ok(bytes)
}
fn cipher(password: &str, salt: &[u8]) -> NotebookResult<Aes256Gcm> {
    if password.trim().chars().count() < 12 || password.len() > 1024 {
        return Err(NotebookError::Passphrase);
    }
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| NotebookError::Backup)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| NotebookError::Backup)?;
    Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| NotebookError::Backup)
}
fn write_new(path: &Path, header: &[u8], payload: &[u8]) -> NotebookResult<()> {
    let mut out = tempfile::NamedTempFile::new_in(path.parent().ok_or(NotebookError::Backup)?)
        .map_err(|_| NotebookError::Backup)?;
    out.write_all(header)
        .and_then(|_| out.write_all(payload))
        .and_then(|_| out.as_file().sync_all())
        .map_err(|_| NotebookError::Backup)?;
    out.persist_noclobber(path)
        .map_err(|_| NotebookError::Backup)?;
    Ok(())
}

impl NotebookService {
    pub fn backup(&self, path: &Path, book: Notebook) -> NotebookResult<()> {
        self.write_archive(path, book, None)
    }
    pub fn portable_backup(
        &self,
        path: &Path,
        book: Notebook,
        password: &str,
    ) -> NotebookResult<()> {
        self.write_archive(path, book, Some(password))
    }
    fn write_archive(
        &self,
        path: &Path,
        mut book: Notebook,
        pass: Option<&str>,
    ) -> NotebookResult<()> {
        self.hydrate(book.revision, &mut book.notes)?;
        let mut payload = pack(book.validated_snapshot()?)?;
        drop(book);
        let Some(pass) = pass else {
            return write_new(path, &[], &self.vault.seal_notes(&payload)?);
        };
        let mut header = [0u8; HEADER];
        header[..PORTABLE.len()].copy_from_slice(PORTABLE);
        getrandom::getrandom(&mut header[PORTABLE.len()..]).map_err(|_| NotebookError::Backup)?;
        let crypto = cipher(pass, &header[PORTABLE.len()..HEADER - 12])?;
        crypto
            .encrypt_in_place(
                Nonce::from_slice(&header[HEADER - 12..]),
                &header,
                &mut payload,
            )
            .map_err(|_| NotebookError::Backup)?;
        write_new(path, &header, &payload)
    }

    pub fn open_backup(&self, path: &Path) -> NotebookResult<Notebook> {
        self.read_archive(path, None)
    }
    pub fn open_portable(&self, path: &Path, password: &str) -> NotebookResult<Notebook> {
        self.read_archive(path, Some(password))
    }
    fn read_archive(&self, path: &Path, pass: Option<&str>) -> NotebookResult<Notebook> {
        let revision = self.store.notebook_ref()?.map_or(0, |(_, r)| r);
        let meta = path.metadata().map_err(|_| NotebookError::Backup)?;
        if !meta.is_file() || meta.len() > MAX_FILE as u64 {
            return Err(NotebookError::Backup);
        }
        let mut file = std::fs::File::open(path).map_err(|_| NotebookError::Backup)?;
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header)
            .map_err(|_| NotebookError::Backup)?;
        let portable = header.starts_with(PORTABLE);
        if portable && pass.is_none() {
            return Err(NotebookError::NeedsPassword);
        }
        if !portable && pass.is_some() {
            return Err(NotebookError::Authentication);
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        if !portable {
            bytes.extend_from_slice(&header);
        }
        file.take((MAX_FILE - HEADER + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| NotebookError::Backup)?;
        if bytes.len() + if portable { HEADER } else { 0 } != meta.len() as usize {
            return Err(NotebookError::Backup);
        }
        let raw = if let Some(pass) = pass {
            cipher(pass, &header[PORTABLE.len()..HEADER - 12])?
                .decrypt_in_place(
                    Nonce::from_slice(&header[HEADER - 12..]),
                    &header,
                    &mut bytes,
                )
                .map_err(|_| NotebookError::Authentication)?;
            bytes
        } else {
            self.vault.open_notes(&bytes)?
        };
        let raw = unpack(raw, MAX_NOTEBOOK_BYTES)?;
        let mut book: Notebook =
            serde_json::from_slice(&raw).map_err(|_| NotebookError::Corrupt)?;
        drop(raw);
        book.validate()?;
        book.revision = revision;
        Ok(book)
    }
}
