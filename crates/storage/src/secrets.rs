//! `Secrets`: passwords kept encrypted on disk (XChaCha20-Poly1305), one file each, in a folder
//! only the user can read. The key comes from a random file next to them and this PC's id, so
//! copied files are useless on another PC. A program of the same user can still decrypt them.
//! Must not log nor print a secret.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

use crate::error::{StorageError, StorageResult};
use crate::fsutil;

/// Name of the NAS account's password.
pub const NAS_PASSWORD: &str = "nas-password";

const KEY_FILE: &str = "key";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const MACHINE_ID: &str = "/etc/machine-id";

/// Encrypted passwords of one folder.
#[derive(Debug, Clone)]
pub struct Secrets {
    dir: PathBuf,
    machine_id: PathBuf,
}

impl Secrets {
    /// Secrets stored in `dir` (created when the first one is saved).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            machine_id: MACHINE_ID.into(),
        }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether a secret is stored under `name`.
    pub fn has(&self, name: &str) -> bool {
        self.dir.join(name).is_file()
    }

    /// Encrypts and stores `value` under `name`.
    pub fn set(&self, name: &str, value: &str) -> StorageResult<()> {
        self.create_dir()?;
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let encrypted = self
            .cipher(true)?
            .encrypt(&nonce, payload(name, value.as_bytes()))
            .map_err(|_| StorageError::Secret("cannot be encrypted"))?;
        let mut bytes = nonce.to_vec();
        bytes.extend(encrypted);
        fsutil::write_private(&self.dir.join(name), &bytes)
    }

    /// The secret stored under `name`; `None` when there is none.
    pub fn get(&self, name: &str) -> StorageResult<Option<String>> {
        let Some(bytes) = read(&self.dir.join(name))? else {
            return Ok(None);
        };
        let unreadable = StorageError::Secret("cannot be decrypted, type it again");
        if bytes.len() < NONCE_LEN {
            return Err(unreadable);
        }
        let (nonce, encrypted) = bytes.split_at(NONCE_LEN);
        self.cipher(false)?
            .decrypt(XNonce::from_slice(nonce), payload(name, encrypted))
            .ok()
            .and_then(|plain| String::from_utf8(plain).ok())
            .map(Some)
            .ok_or(unreadable)
    }

    /// Forgets the secret stored under `name`.
    pub fn remove(&self, name: &str) -> StorageResult<()> {
        let path = self.dir.join(name);
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(StorageError::io("cannot delete", path, e))
            }
            _ => Ok(()),
        }
    }

    fn create_dir(&self) -> StorageResult<()> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| StorageError::io("cannot create directory", &self.dir, e))?;
        std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| StorageError::io("cannot protect", &self.dir, e))
    }

    /// The cipher with this PC's key; `create` makes the key file when it is missing.
    fn cipher(&self, create: bool) -> StorageResult<XChaCha20Poly1305> {
        let path = self.dir.join(KEY_FILE);
        let random = match read(&path)? {
            Some(bytes) if bytes.len() == KEY_LEN => bytes,
            _ if create => {
                let bytes = XChaCha20Poly1305::generate_key(&mut OsRng).to_vec();
                fsutil::write_private(&path, &bytes)?;
                bytes
            }
            _ => return Err(StorageError::Secret("its key is missing, type it again")),
        };
        // Without a machine id (rare) the random part alone still protects the file.
        let machine = std::fs::read(&self.machine_id).unwrap_or_default();
        let key = Sha256::new()
            .chain_update(b"lico secrets v1")
            .chain_update(&random)
            .chain_update(machine.trim_ascii())
            .finalize();
        Ok(XChaCha20Poly1305::new(Key::from_slice(&key)))
    }
}

/// The name is authenticated too: a file renamed to another secret is refused.
fn payload<'a>(name: &'a str, msg: &'a [u8]) -> Payload<'a, 'a> {
    Payload {
        msg,
        aad: name.as_bytes(),
    }
}

fn read(path: &Path) -> StorageResult<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(StorageError::io("cannot read", path, e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "p@ss w0rd'\"é";

    #[test]
    fn round_trips_encrypted_in_private_files() {
        let tmp = tempfile::tempdir().unwrap();
        let secrets = Secrets::new(tmp.path().join("secrets"));
        assert_eq!(secrets.get(NAS_PASSWORD).unwrap(), None);
        secrets.set(NAS_PASSWORD, "old").unwrap();
        secrets.set(NAS_PASSWORD, PASSWORD).unwrap();
        assert!(secrets.has(NAS_PASSWORD));
        assert_eq!(
            secrets.get(NAS_PASSWORD).unwrap().as_deref(),
            Some(PASSWORD)
        );
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(secrets.dir()), 0o700);
        for file in [NAS_PASSWORD, KEY_FILE] {
            let path = secrets.dir().join(file);
            assert_eq!(mode(&path), 0o600);
            let bytes = std::fs::read(&path).unwrap();
            assert!(!bytes.windows(4).any(|w| w == b"p@ss"), "{file} in clear");
        }
        secrets.remove(NAS_PASSWORD).unwrap();
        secrets.remove(NAS_PASSWORD).unwrap();
        assert!(!secrets.has(NAS_PASSWORD));
    }

    #[test]
    fn refused_on_another_pc_without_key_or_damaged() {
        let tmp = tempfile::tempdir().unwrap();
        let mut secrets = Secrets::new(tmp.path());
        secrets.set(NAS_PASSWORD, PASSWORD).unwrap();
        let file = tmp.path().join(NAS_PASSWORD);
        std::fs::copy(&file, tmp.path().join("other")).unwrap();
        assert!(secrets.get("other").is_err(), "renamed");

        let id = tmp.path().join("machine-id");
        std::fs::write(&id, "another pc\n").unwrap();
        secrets.machine_id = id;
        assert!(secrets.get(NAS_PASSWORD).is_err(), "other PC");

        let secrets = Secrets::new(tmp.path());
        std::fs::remove_file(tmp.path().join(KEY_FILE)).unwrap();
        assert!(secrets.get(NAS_PASSWORD).is_err(), "no key");
        secrets.set(NAS_PASSWORD, "new").unwrap();
        assert_eq!(secrets.get(NAS_PASSWORD).unwrap().as_deref(), Some("new"));
        std::fs::write(&file, b"short").unwrap();
        assert!(secrets.get(NAS_PASSWORD).is_err(), "damaged");
    }
}
