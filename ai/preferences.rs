fn unprotect(input: &[u8]) -> io::Result<Vec<u8>> {
    let src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    // User-scoped DPAPI. The system allocates the output buffer.
    unsafe {
        let ok = CryptUnprotectData(
            &src,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut dst,
        );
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

// Only read the existing phone trust. All writes are confined to PinMicAI.
use crate::convert::{Patch, PRESETS};
use pinmic::{valid_voice, DEFAULT_VOICE};
use std::{
    env, fs, io,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU16, AtomicU32, Ordering},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
static VOICE: AtomicU16 = AtomicU16::new(DEFAULT_VOICE);
static PATCH: AtomicU32 = AtomicU32::new(0);
fn home() -> io::Result<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Local profile unavailable"))
}
pub fn saved() -> Option<[u8; 32]> {
    let p = home().ok()?.join("PinMic").join("phone.bin");
    if !(1..=4096).contains(&fs::metadata(&p).ok()?.len()) {
        return None;
    }
    unprotect(&fs::read(p).ok()?).ok()?.try_into().ok()
}
pub fn voice() -> u16 {
    VOICE.load(Ordering::Relaxed)
}
pub fn update(v: u16) -> bool {
    valid_voice(v) && VOICE.swap(v, Ordering::Relaxed) != v
}
pub fn patch() -> Patch {
    Patch::unpack(PATCH.load(Ordering::Relaxed)).unwrap_or(PRESETS[0].1)
}
pub fn select(p: Patch) {
    PATCH.store(p.pack(), Ordering::Relaxed);
}
pub fn load() {
    select(PRESETS[0].1);
    let Ok(home) = home() else { return };
    let Ok(v) = fs::read(home.join("PinMicAI").join("profile.bin")) else {
        return;
    };
    if v.len() != 6 {
        return;
    }
    if let Some(p) = Patch::unpack(u32::from_le_bytes(v[..4].try_into().unwrap())) {
        select(p);
    }
    update(u16::from_le_bytes([v[4], v[5]]));
}
pub fn save() -> io::Result<()> {
    let dir = home()?.join("PinMicAI");
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("profile.tmp");
    let mut data = patch().pack().to_le_bytes().to_vec();
    data.extend(voice().to_le_bytes());
    fs::write(&tmp, data)?;
    fs::rename(tmp, dir.join("profile.bin"))
}
