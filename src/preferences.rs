//! Per-user settings. Only the voice profile is readable as plain bytes.
use pinmic::{valid_voice, DEFAULT_VOICE};
use std::{
    env, fs, io,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU16, Ordering},
        Mutex,
    },
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

static VOICE: AtomicU16 = AtomicU16::new(DEFAULT_VOICE);
static LOCK: Mutex<()> = Mutex::new(());
fn path(name: &str) -> io::Result<PathBuf> {
    let home =
        env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LocalAppData unavailable"))?;
    let dir = PathBuf::from(home).join("PinMic");
    fs::create_dir_all(&dir)?;
    Ok(dir.join(name))
}
fn replace(file: &str, data: &[u8]) -> io::Result<()> {
    let dest = path(file)?;
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, dest)
}
pub fn voice() -> u16 {
    VOICE.load(Ordering::Relaxed)
}
pub fn update(word: u16) -> bool {
    valid_voice(word) && VOICE.swap(word, Ordering::Relaxed) != word
}
pub fn load() {
    if let Ok(v) = path("voice.bin").and_then(fs::read) {
        if let Ok(pair) = v.try_into() {
            update(u16::from_le_bytes(pair));
        }
    }
}
pub fn save_voice() -> io::Result<()> {
    replace("voice.bin", &voice().to_le_bytes())
}

fn protect(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    // User-scoped DPAPI. The system allocates the output buffer.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if dst.pbData.is_null() {
            return Err(io::Error::other("No DPAPI data"));
        }
        let out = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(out)
    }
}
pub fn saved() -> Option<[u8; 32]> {
    let _guard = LOCK.lock().ok()?;
    let v = fs::read(path("phone.bin").ok()?).ok()?;
    if v.is_empty() || v.len() > 4096 {
        return None;
    }
    protect(&v, false).ok()?.try_into().ok()
}
pub fn remember(key: [u8; 32]) -> io::Result<()> {
    let _guard = LOCK.lock().unwrap();
    replace("phone.bin", &protect(&key, true)?)
}
pub fn forget() -> io::Result<()> {
    let _guard = LOCK.lock().unwrap();
    match fs::remove_file(path("phone.bin")?) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_user_protection() {
        let mut key = [0; 32];
        getrandom::getrandom(&mut key).unwrap();
        let blob = protect(&key, true).unwrap();
        assert_ne!(blob, key);
        assert_eq!(protect(&blob, false).unwrap(), key);
    }
}
