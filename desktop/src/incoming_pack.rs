//! Stage the file explicitly handed to this desktop app by the OS. The sidecar
//! exposes only the generated token and never accepts arbitrary system paths.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 96 * 1024 * 1024;
static COUNTER: AtomicU64 = AtomicU64::new(0);
pub fn stage(app_data: &Path, source: &Path) -> io::Result<String> {
    if !source
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case("1qpack"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected .1qpack",
        ));
    }
    let file = File::open(source)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid .1qpack size",
        ));
    }
    let inbox = app_data.join("incoming-qpacks");
    fs::create_dir_all(&inbox)?;
    for entry in fs::read_dir(&inbox)?.flatten() {
        let expired = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        if expired && entry.path().extension().and_then(|x| x.to_str()) == Some("1qpack") {
            let _ = fs::remove_file(entry.path());
        }
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos() as u64;
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed) as u32;
    let key = format!("{time:016x}{:08x}{counter:08x}", std::process::id());
    let dest = inbox.join(format!("{key}.1qpack"));
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&dest)?;
    let result = io::copy(&mut file.take(LIMIT + 1), &mut out).and_then(|n| {
        if n > LIMIT {
            Err(io::Error::other("file changed during open"))
        } else {
            out.sync_all()
        }
    });
    if let Err(error) = result {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    Ok(key)
}

pub fn valid_key(key: &str) -> bool {
    key.len() == 32
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_exactly_32_lowercase_hex_digits() {
        let key = "0123456789abcdef0123456789abcdef";
        assert!(valid_key(key));
        for invalid in [
            String::new(),
            key[..31].into(),
            format!("{key}0"),
            key.to_uppercase(),
            key.replace('a', "/"),
        ] {
            assert!(!valid_key(&invalid));
        }
    }

    #[test]
    fn stage_copies_bytes_with_unique_keys_and_rejects_invalid_inputs() {
        let root = std::env::temp_dir().join(format!(
            "onequestion-stage-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("original.1QPACK");
        fs::write(&source, b"fixture").unwrap();
        let a = stage(&root, &source).unwrap();
        let b = stage(&root, &source).unwrap();
        assert_ne!(a, b);
        let inbox = root.join("incoming-qpacks");
        for key in [a, b] {
            assert!(valid_key(&key));
            assert_eq!(
                fs::read(inbox.join(format!("{key}.1qpack"))).unwrap(),
                b"fixture"
            );
        }
        fs::write(root.join("other.zip"), b"fixture").unwrap();
        assert_eq!(
            stage(&root, &root.join("other.zip")).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let empty = File::create(&source).unwrap();
        assert_eq!(
            stage(&root, &source).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        empty.set_len(LIMIT + 1).unwrap();
        drop(empty);
        assert_eq!(
            stage(&root, &source).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(fs::read_dir(inbox).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }
}
