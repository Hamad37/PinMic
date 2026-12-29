//! Adapter for the installed x64 AudioRelay 0.27.5 user-mode bridge.
//! Only the exact binary tested here can use this narrow JNI ABI adapter.
//! All calls are synchronous on the receiver thread. No JVM is started.
use pinmic::STEREO;
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_void, CStr},
    ptr,
};
use windows_sys::Win32::System::LibraryLoader::*;
const DLL: &str = r"C:\Program Files (x86)\AudioRelay\runtime\bin\native-driver.dll";
const HASH: &str = "13a3050d7e5f9ebcbaca044e8ee35e93e9c1180e24e188a52dc48a23dfd2499c";
type Obj = *mut c_void;
type Init = unsafe extern "system" fn(*mut Env, Obj, i32);
type Write = unsafe extern "system" fn(*mut Env, Obj, Obj, i32, i32) -> i32;

#[repr(C)]
struct Env {
    table: *const usize,
    failed: bool,
}
unsafe extern "system" fn elements(_: *mut Env, a: Obj, copy: *mut u8) -> Obj {
    if !copy.is_null() {
        *copy = 0;
    }
    a
}
unsafe extern "system" fn release(_: *mut Env, _: Obj, _: Obj, _: i32) {}
unsafe extern "system" fn length(_: *mut Env, _: Obj) -> i32 {
    STEREO as i32
}
unsafe extern "system" fn region(e: *mut Env, a: Obj, offset: i32, len: i32, dst: Obj) {
    if offset < 0 || len < 0 || offset as usize + len as usize > STEREO || dst.is_null() {
        (*e).failed = true;
        return;
    }
    ptr::copy_nonoverlapping(
        a.cast::<u8>().add(offset as usize),
        dst.cast::<u8>(),
        len as usize,
    );
}
unsafe extern "system" fn exception(e: *mut Env) -> u8 {
    (*e).failed as u8
}
unsafe extern "system" fn occurred(e: *mut Env) -> Obj {
    if (*e).failed {
        e.cast()
    } else {
        ptr::null_mut()
    }
}
unsafe extern "system" fn clear(_: *mut Env) {}
unsafe extern "system" fn discard(_: *mut Env, _: Obj) {}
unsafe extern "system" fn token(e: *mut Env, _: Obj) -> Obj {
    e.cast()
}
unsafe extern "system" fn method(e: *mut Env, _: Obj, _: Obj, _: Obj) -> Obj {
    e.cast()
}
unsafe extern "system" fn object(e: *mut Env, _: Obj, _: Obj, _: Obj) -> Obj {
    e.cast()
}
unsafe extern "system" fn throw(e: *mut Env, _: Obj) -> i32 {
    (*e).failed = true;
    0
}
unsafe extern "system" fn throw_new(e: *mut Env, _: Obj, _: *const c_char) -> i32 {
    (*e).failed = true;
    0
}

pub struct Driver {
    table: Box<[usize; 234]>,
    init: Init,
    send: Write,
}
impl Driver {
    pub fn open() -> Result<Self, String> {
        let missing =
            "Install AudioRelay 0.27.5 with its Virtual Mic driver in the default folder.";
        let bytes = std::fs::read(DLL).map_err(|_| missing.to_owned())?;
        if format!("{:x}", Sha256::digest(&bytes)) != HASH {
            return Err(
                "This AudioRelay driver bridge version has not been tested. Expected 0.27.5 x64."
                    .into(),
            );
        }
        // The pinned DLL depends only on kernel32.dll. Load from Program Files, never PATH.
        let path = DLL.encode_utf16().chain([0]).collect::<Vec<_>>();
        let (init, send) = unsafe {
            let dll = LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let sym =
                |name: &CStr| GetProcAddress(dll, name.as_ptr().cast()).ok_or(missing.to_owned());
            let init = sym(
                c"Java_com_azefsw_audioconnect_drivers_jni_MicDriverJni_initializeBufferQueue",
            )?;
            let write = sym(c"Java_com_azefsw_audioconnect_drivers_jni_MicDriverJni_writeBytes")?;
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Init>(init),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Write>(write),
            )
        };
        let mut t = Box::new([0usize; 234]);
        // JNI 1.8 function table indices. Byte arrays are borrowed for one call.
        macro_rules! slot {
            ($i:expr,$f:ident) => {
                t[$i] = $f as *const () as usize
            };
        }
        slot!(6, token);
        slot!(13, throw);
        slot!(14, throw_new);
        slot!(15, occurred);
        slot!(16, clear);
        slot!(17, clear);
        slot!(21, token);
        slot!(22, discard);
        slot!(23, discard);
        slot!(25, token);
        slot!(28, object);
        slot!(29, object);
        slot!(30, object);
        slot!(31, token);
        slot!(33, method);
        slot!(167, token);
        slot!(171, length);
        slot!(184, elements);
        slot!(192, release);
        slot!(200, region);
        slot!(222, elements);
        slot!(223, release);
        slot!(228, exception);
        Ok(Self {
            table: t,
            init,
            send,
        })
    }
    fn env(&self) -> Env {
        Env {
            table: self.table.as_ptr(),
            failed: false,
        }
    }
    pub fn reset(&mut self) -> Result<(), String> {
        let mut env = self.env();
        unsafe {
            (self.init)(
                &mut env,
                ptr::null_mut(),
                (STEREO * crate::reserve::CAPACITY) as i32,
            );
        }
        if env.failed {
            return Err("Cannot open Virtual Mic. Close AudioRelay and check its driver.".into());
        }
        Ok(())
    }
    pub fn write(&mut self, b: &[u8; STEREO]) -> Result<i32, String> {
        let mut env = self.env();
        let queued = unsafe {
            (self.send)(
                &mut env,
                ptr::null_mut(),
                b.as_ptr() as Obj,
                0,
                STEREO as i32,
            )
        };
        if env.failed || queued < 0 {
            return Err("Virtual Mic write failed. Close AudioRelay and check its driver.".into());
        }
        Ok(queued)
    }
}
