use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

const MAX_TOKEN_BYTES: usize = 64 * 1024;
const EXTENSION: &str = "dpapi";

pub(super) fn account_key(uuid: &str) -> Result<String, String> {
    let key = uuid.replace('-', "").to_ascii_lowercase();
    if key.len() != 32 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid Minecraft account ID.".into());
    }
    Ok(key)
}

pub(super) struct RefreshStore(PathBuf);

impl RefreshStore {
    pub(super) fn open(data: &Path) -> io::Result<Self> {
        let name = "microsoft-sessions";
        let path = data.join(name);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        if fs::canonicalize(&path)? != fs::canonicalize(data)?.join(name) {
            return Err(io::Error::other("Invalid Microsoft session storage path"));
        }
        Ok(Self(path))
    }

    fn path(&self, uuid: &str) -> io::Result<PathBuf> {
        let key = account_key(uuid).map_err(io::Error::other)?;
        Ok(self.0.join(format!("{key}.{EXTENSION}")))
    }

    pub(super) fn load(&self, uuid: &str) -> io::Result<Option<String>> {
        let path = self.path(uuid)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() <= 2 * MAX_TOKEN_BYTES as u64 => {}
            Ok(_) => return Err(io::Error::other("Invalid Microsoft session file")),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        let bytes = protect::transform(&fs::read(path)?, false)?;
        String::from_utf8(bytes).map(Some).map_err(io::Error::other)
    }

    pub(super) fn save(&self, uuid: &str, token: &str) -> io::Result<()> {
        if token.is_empty() || token.len() > MAX_TOKEN_BYTES {
            return Err(io::Error::other(
                "Invalid Microsoft refresh credential size",
            ));
        }
        let path = self.path(uuid)?;
        let encrypted = protect::transform(token.as_bytes(), true)?;
        let mut file = tempfile::NamedTempFile::new_in(&self.0)?;
        file.write_all(&encrypted)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    pub(super) fn forget(&self, uuid: Option<&str>) -> io::Result<()> {
        if let Some(uuid) = uuid {
            return remove_if_exists(&self.path(uuid)?);
        }
        for entry in fs::read_dir(&self.0)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) == Some(EXTENSION)
                && path
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .is_some_and(|stem| account_key(stem).is_ok_and(|key| key == stem))
                && entry.file_type()?.is_file()
            {
                remove_if_exists(&path)?;
            }
        }
        Ok(())
    }
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(windows)]
mod protect {
    use std::{io, ptr, slice};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };

    pub(super) fn transform(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // DPAPI allocates the result with LocalAlloc. No credential prompt is needed.
        let succeeded = unsafe {
            if encrypt {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if succeeded == 0 {
            return Err(io::Error::last_os_error());
        }
        if output.pbData.is_null() {
            return Err(io::Error::other(
                "Windows returned an empty session credential",
            ));
        }
        let bytes = unsafe {
            let bytes = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            bytes
        };
        Ok(bytes)
    }
}

#[cfg(not(windows))]
mod protect {
    pub(super) fn transform(_: &[u8], _: bool) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::other(
            "Microsoft session storage requires Windows",
        ))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn protects_rotates_and_forgets_credentials_per_account() {
        let root = tempfile::tempdir().unwrap();
        let store = RefreshStore::open(root.path()).unwrap();
        let first = "12345678-1234-1234-1234-1234567890AB";
        let second = "abcdefabcdefabcdefabcdefabcdefab";
        assert_eq!(store.load(first).unwrap(), None);
        assert!(store.save("../escape", "sample").is_err());
        store.save(first, "sample-first").unwrap();
        store.save(second, "sample-second").unwrap();
        let disk = fs::read(store.path(first).unwrap()).unwrap();
        assert!(!disk.windows(12).any(|part| part == b"sample-first"));
        store.save(first, "sample-rotated").unwrap();
        assert_eq!(
            store.load(first).unwrap().as_deref(),
            Some("sample-rotated")
        );
        store.forget(Some(first)).unwrap();
        assert_eq!(store.load(first).unwrap(), None);
        assert_eq!(
            store.load(second).unwrap().as_deref(),
            Some("sample-second")
        );
        store.forget(None).unwrap();
        assert_eq!(store.load(second).unwrap(), None);
    }
}
