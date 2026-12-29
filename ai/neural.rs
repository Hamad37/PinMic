//! Single-owner FFI for the Beatrice 2 RC0 model API. We validate all
//! model sizes and hashes before handing paths to the native reader.
#![allow(non_snake_case)]
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_void, CString},
    fs,
    path::Path,
};
type Obj = *mut c_void;
#[link(name = "beatrice", kind = "static")]
extern "C" {
    fn Beatrice20rc0_CreatePhoneExtractor() -> Obj;
    fn Beatrice20rc0_DestroyPhoneExtractor(p: Obj);
    fn Beatrice20rc0_ReadPhoneExtractorParameters(p: Obj, file: *const c_char) -> i32;
    fn Beatrice20rc0_CreatePitchEstimator() -> Obj;
    fn Beatrice20rc0_DestroyPitchEstimator(p: Obj);
    fn Beatrice20rc0_ReadPitchEstimatorParameters(p: Obj, file: *const c_char) -> i32;
    fn Beatrice20rc0_CreateWaveformGenerator() -> Obj;
    fn Beatrice20rc0_DestroyWaveformGenerator(p: Obj);
    fn Beatrice20rc0_ReadWaveformGeneratorParameters(p: Obj, file: *const c_char) -> i32;
    fn Beatrice20rc0_CreateEmbeddingSetter() -> Obj;
    fn Beatrice20rc0_DestroyEmbeddingSetter(p: Obj);
    fn Beatrice20rc0_ReadEmbeddingSetterParameters(p: Obj, file: *const c_char) -> i32;
    fn Beatrice20rc0_CreatePhoneContext1() -> Obj;
    fn Beatrice20rc0_DestroyPhoneContext1(p: Obj);
    fn Beatrice20rc0_CreatePitchContext1() -> Obj;
    fn Beatrice20rc0_DestroyPitchContext1(p: Obj);
    fn Beatrice20rc0_CreateWaveformContext1() -> Obj;
    fn Beatrice20rc0_DestroyWaveformContext1(p: Obj);
    fn Beatrice20rc0_CreateEmbeddingContext() -> Obj;
    fn Beatrice20rc0_DestroyEmbeddingContext(p: Obj);
    fn Beatrice20rc0_ReadNSpeakers(file: *const c_char, n: *mut i32) -> i32;
    fn Beatrice20rc0_ReadSpeakerEmbeddings(
        file: *const c_char,
        book: *mut f32,
        add: *mut f32,
        form: *mut f32,
        kv: *mut f32,
    ) -> i32;
    fn Beatrice20rc0_SetCodebook(ctx: Obj, p: *const f32);
    fn Beatrice20rc0_SetVQNumNeighbors(ctx: Obj, n: i32);
    fn Beatrice20rc0_SetAdditiveSpeakerEmbedding(es: Obj, p: *const f32, ctx: Obj, wc: Obj);
    fn Beatrice20rc0_SetFormantShiftEmbedding(es: Obj, p: *const f32, ctx: Obj, wc: Obj);
    fn Beatrice20rc0_RegisterKeyValueSpeakerEmbedding(es: Obj, p: *const f32, ctx: Obj);
    fn Beatrice20rc0_SetKeyValueSpeakerEmbedding(es: Obj, i: i32, ctx: Obj, wc: Obj);
    fn Beatrice20rc0_ExtractPhone1(e: Obj, x: *const f32, y: *mut f32, ctx: Obj);
    fn Beatrice20rc0_EstimatePitch1(e: Obj, x: *const f32, p: *mut i32, y: *mut f32, ctx: Obj);
    fn Beatrice20rc0_GenerateWaveform1(
        e: Obj,
        x: *const f32,
        p: *const i32,
        f: *const f32,
        y: *mut f32,
        ctx: Obj,
    );
}
struct Owned(Obj, unsafe extern "C" fn(Obj));
impl Owned {
    fn new(
        create: unsafe extern "C" fn() -> Obj,
        free: unsafe extern "C" fn(Obj),
    ) -> Result<Self, String> {
        let p = unsafe { create() };
        if p.is_null() {
            return Err("AI allocation failed".into());
        }
        Ok(Self(p, free))
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
const N: usize = 100;
const BOOK: usize = 512 * 128;
const KV: usize = 384 * 128;
pub struct Model {
    pe: Owned,
    pt: Owned,
    wg: Owned,
    es: Owned,
    books: Vec<f32>,
    add: Vec<f32>,
    forms: Vec<f32>,
    kv: Vec<f32>,
}
fn verified(dir: &Path, name: &str, n: u64, sha: &str) -> Result<CString, String> {
    let path = dir.join(name);
    let fail = || format!("Check model/{name} and restart PinMic AI.");
    if fs::metadata(&path).map_err(|_| fail())?.len() != n {
        return Err(fail());
    }
    let blob = fs::read(&path).map_err(|_| fail())?;
    if format!("{:x}", Sha256::digest(&blob)) != sha {
        return Err(fail());
    }
    CString::new(path.to_str().ok_or_else(fail)?).map_err(|_| fail())
}
fn check(n: i32) -> Result<(), String> {
    if n != 0 {
        Err(format!("Cannot load AI voice data ({n})."))
    } else {
        Ok(())
    }
}
impl Model {
    pub fn load(dir: &Path) -> Result<Self, String> {
        if !(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")) {
            return Err("This voice engine needs AVX2 and FMA support.".into());
        }
        let mut m = Self {
            pe: Owned::new(
                Beatrice20rc0_CreatePhoneExtractor,
                Beatrice20rc0_DestroyPhoneExtractor,
            )?,
            pt: Owned::new(
                Beatrice20rc0_CreatePitchEstimator,
                Beatrice20rc0_DestroyPitchEstimator,
            )?,
            wg: Owned::new(
                Beatrice20rc0_CreateWaveformGenerator,
                Beatrice20rc0_DestroyWaveformGenerator,
            )?,
            es: Owned::new(
                Beatrice20rc0_CreateEmbeddingSetter,
                Beatrice20rc0_DestroyEmbeddingSetter,
            )?,
            books: vec![0.; N * BOOK],
            add: vec![0.; N * 256],
            forms: vec![0.; 9 * 256],
            kv: vec![0.; N * KV],
        };
        let phone = verified(
            dir,
            "phone_extractor.bin",
            7244608,
            "2fc0f8f2f9af6a1831a38ee236907c1663a25809ed4368dfc1c88288aab60e63",
        )?;
        let pitch = verified(
            dir,
            "pitch_estimator.bin",
            3499136,
            "a99cba14478c6e8a8a727191316f0df5ff1951f968316d5e464356aa5b1708f1",
        )?;
        let wave = verified(
            dir,
            "waveform_generator.bin",
            7921664,
            "d5f9677f04d720fd8c568f1c9f868ef6f9bd9383dd74a0ac5ebc7435b0c50300",
        )?;
        let setter = verified(
            dir,
            "embedding_setter.bin",
            264192,
            "538996859d1d291851f1690a3be1732d0bc8007e17d4f16c5d9febda2cc22e42",
        )?;
        let speaker = verified(
            dir,
            "speaker_embeddings.bin",
            22993408,
            "448595dda15a56e8da064c41f49638a76558c95f7e8ab5b602b78cd922277892",
        )?;
        // The pinned files have 100 speakers, 512x128 codebooks, 256 additive
        // coefficients, 9 formant vectors and 384x128 keys per speaker.
        unsafe {
            check(Beatrice20rc0_ReadPhoneExtractorParameters(
                m.pe.0,
                phone.as_ptr(),
            ))?;
            check(Beatrice20rc0_ReadPitchEstimatorParameters(
                m.pt.0,
                pitch.as_ptr(),
            ))?;
            check(Beatrice20rc0_ReadWaveformGeneratorParameters(
                m.wg.0,
                wave.as_ptr(),
            ))?;
            check(Beatrice20rc0_ReadEmbeddingSetterParameters(
                m.es.0,
                setter.as_ptr(),
            ))?;
            let mut n = 0;
            check(Beatrice20rc0_ReadNSpeakers(speaker.as_ptr(), &mut n))?;
            if n != N as i32 {
                return Err("Unexpected model format.".into());
            }
            check(Beatrice20rc0_ReadSpeakerEmbeddings(
                speaker.as_ptr(),
                m.books.as_mut_ptr(),
                m.add.as_mut_ptr(),
                m.forms.as_mut_ptr(),
                m.kv.as_mut_ptr(),
            ))?;
        }
        Ok(m)
    }
}
pub struct Context {
    pc: Owned,
    ptc: Owned,
    wc: Owned,
    ec: Owned,
    pub speaker: usize,
    pub tone: i8,
}
impl Context {
    pub fn new(model: &Model, speaker: usize, tone: i8) -> Result<Self, String> {
        let mut c = Self {
            pc: Owned::new(
                Beatrice20rc0_CreatePhoneContext1,
                Beatrice20rc0_DestroyPhoneContext1,
            )?,
            ptc: Owned::new(
                Beatrice20rc0_CreatePitchContext1,
                Beatrice20rc0_DestroyPitchContext1,
            )?,
            wc: Owned::new(
                Beatrice20rc0_CreateWaveformContext1,
                Beatrice20rc0_DestroyWaveformContext1,
            )?,
            ec: Owned::new(
                Beatrice20rc0_CreateEmbeddingContext,
                Beatrice20rc0_DestroyEmbeddingContext,
            )?,
            speaker: N,
            tone: 99,
        };
        unsafe {
            Beatrice20rc0_SetVQNumNeighbors(c.pc.0, 0);
        }
        c.select(model, speaker, tone);
        Ok(c)
    }
    pub fn select(&mut self, m: &Model, speaker: usize, tone: i8) {
        let speaker = speaker.min(N - 1);
        let tone = tone.clamp(-4, 4);
        unsafe {
            if self.speaker != speaker {
                Beatrice20rc0_SetCodebook(self.pc.0, m.books[speaker * BOOK..].as_ptr());
                Beatrice20rc0_SetAdditiveSpeakerEmbedding(
                    m.es.0,
                    m.add[speaker * 256..].as_ptr(),
                    self.ec.0,
                    self.wc.0,
                );
                Beatrice20rc0_RegisterKeyValueSpeakerEmbedding(
                    m.es.0,
                    m.kv[speaker * KV..].as_ptr(),
                    self.ec.0,
                );
                for i in 0..4 {
                    Beatrice20rc0_SetKeyValueSpeakerEmbedding(m.es.0, i, self.ec.0, self.wc.0);
                }
                self.speaker = speaker;
                self.tone = 99;
            }
            if self.tone != tone {
                Beatrice20rc0_SetFormantShiftEmbedding(
                    m.es.0,
                    m.forms[(tone + 4) as usize * 256..].as_ptr(),
                    self.ec.0,
                    self.wc.0,
                );
                self.tone = tone;
            }
        }
    }
    pub fn infer(&mut self, m: &Model, input: &[f32; 160], pitch_shift: i32) -> [f32; 240] {
        let (mut ph, mut features, mut pitch, mut y) = ([0.; 128], [0.; 4], 0, [0.; 240]);
        unsafe {
            Beatrice20rc0_ExtractPhone1(m.pe.0, input.as_ptr(), ph.as_mut_ptr(), self.pc.0);
            Beatrice20rc0_EstimatePitch1(
                m.pt.0,
                input.as_ptr(),
                &mut pitch,
                features.as_mut_ptr(),
                self.ptc.0,
            );
            pitch = (pitch + pitch_shift * 8).clamp(1, 447);
            Beatrice20rc0_GenerateWaveform1(
                m.wg.0,
                ph.as_ptr(),
                &pitch,
                features.as_ptr(),
                y.as_mut_ptr(),
                self.wc.0,
            );
        }
        y
    }
}
