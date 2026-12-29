//! One foreground service worker owns the native session. AudioRecord writes
//! to a reusable direct ByteBuffer that is valid through each synchronous call.
use super::*;
use jni_sys::{jbyteArray, jclass, jint, jlong, jobject, JNIEnv};

#[no_mangle]
pub unsafe extern "system" fn Java_app_pinmic_MicService_pair(
    env: *mut JNIEnv,
    service: jobject,
    host: jint,
    pin: jint,
    trust: jbyteArray,
) -> jlong {
    let pc = SocketAddr::from((Ipv4Addr::from(host as u32), PORT));
    // This synchronous native method runs on the service's sole worker thread.
    let jni = &**env;
    let class = jni.GetObjectClass.unwrap()(env, service);
    if class.is_null() {
        return -3;
    }
    let stop = jni.GetFieldID.unwrap()(env, class, c"stopping".as_ptr(), c"Z".as_ptr());
    if stop.is_null() {
        return -3;
    }
    if trust.is_null() || jni.GetArrayLength.unwrap()(env, trust) != 32 {
        return -3;
    }
    let mut secret = [0u8; 32];
    jni.GetByteArrayRegion.unwrap()(env, trust, 0, 32, secret.as_mut_ptr().cast());
    match Phone::remembered(
        pc,
        if pin < 0 { None } else { Some(pin as u32) },
        &mut secret,
        || jni.GetBooleanField.unwrap()(env, service, stop) == 0,
    ) {
        Ok(p) => {
            jni.SetByteArrayRegion.unwrap()(env, trust, 0, 32, secret.as_ptr().cast());
            Box::into_raw(Box::new(p)) as jlong
        }
        Err(Failure::Pin) => -2,
        Err(Failure::NoReply) => -1,
        _ => -3,
    }
}
#[no_mangle]
pub unsafe extern "system" fn Java_app_pinmic_MicService_push(
    env: *mut JNIEnv,
    _: jclass,
    handle: jlong,
    buf: jobject,
    visible: jni_sys::jboolean,
    voice: jint,
) -> jint {
    if handle == 0 || buf.is_null() {
        return -1;
    }
    let jni = &**env;
    if jni.GetDirectBufferCapacity.unwrap()(env, buf) != MONO as i64 {
        return -1;
    }
    let data = jni.GetDirectBufferAddress.unwrap()(env, buf) as *const [u8; MONO];
    if data.is_null() {
        return -1;
    }
    let p = &mut *(handle as *mut Phone);
    if (0..8192).contains(&voice) {
        p.set_voice(voice as u16)
    }
    if p.audio(&*data).is_err() {
        return -2;
    }
    if visible != 0 && p.seq.is_multiple_of(20) {
        let peak = (*data)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() as jint)
            .max()
            .unwrap_or(0);
        ((p.voice().unwrap_or(0x7fff) as jint) << 16) | peak
    } else {
        0x7fffffff
    }
}
#[no_mangle]
pub unsafe extern "system" fn Java_app_pinmic_MicService_disconnect(
    _: *mut JNIEnv,
    _: jclass,
    handle: jlong,
) {
    if handle != 0 {
        drop(Box::from_raw(handle as *mut Phone))
    }
}
