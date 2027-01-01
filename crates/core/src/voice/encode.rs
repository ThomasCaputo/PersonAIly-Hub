//! I file audio della sintesi vocale (ADR 0039): WAV scritto qui, MP3 con il
//! codificatore di Media Foundation di Windows. L'audio arriva un pezzo alla
//! volta e si scrive subito: la memoria non cresce con la lunghezza del testo.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::audio::Resampler;
use crate::error::{Error, Result};

/// Il formato del file da creare.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    #[default]
    Mp3,
    Wav,
}

impl AudioFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }

    pub fn from_extension(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "mp3" => Some(Self::Mp3),
            "wav" => Some(Self::Wav),
            _ => None,
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Mp3 => "audio/mpeg",
            Self::Wav => "audio/wav",
        }
    }
}

/// Il bitrate degli MP3 (mono).
pub const MP3_BITRATE: u32 = 128_000;

/// Chi riceve l'audio (mono, campioni tra -1 e 1, alla frequenza data alla
/// creazione) e lo scrive nel file.
pub trait AudioWriter {
    fn write(&mut self, samples: &[f32]) -> Result<()>;
    /// Chiude il file; senza questa chiamata il file è incompleto.
    fn finish(self: Box<Self>) -> Result<()>;
}

/// Apre il file `path` nel formato `format` per audio a `rate` Hz.
pub fn create(path: &Path, format: AudioFormat, rate: u32) -> Result<Box<dyn AudioWriter>> {
    match format {
        AudioFormat::Wav => Ok(Box::new(WavWriter::create(path, rate)?)),
        AudioFormat::Mp3 => Ok(Box::new(Mp3Writer::create(path, rate)?)),
    }
}

/// Da campione in virgola mobile a 16 bit, senza sforare.
fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

// ── WAV ─────────────────────────────────────────────────────────────────

/// WAV PCM 16 bit mono. Le dimensioni nell'intestazione si scrivono alla fine.
pub struct WavWriter {
    file: BufWriter<File>,
    data_bytes: u64,
}

/// Oltre i 4 GB il WAV non sa dire la sua lunghezza.
const WAV_MAX_DATA: u64 = u32::MAX as u64 - 44;

impl WavWriter {
    pub fn create(path: &Path, rate: u32) -> Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        let mut header = Vec::with_capacity(44);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes()); // PCM
        header.extend_from_slice(&1u16.to_le_bytes()); // mono
        header.extend_from_slice(&rate.to_le_bytes());
        header.extend_from_slice(&(rate.saturating_mul(2)).to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&0u32.to_le_bytes());
        file.write_all(&header)?;
        Ok(Self {
            file,
            data_bytes: 0,
        })
    }
}

impl AudioWriter for WavWriter {
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        if self.data_bytes + samples.len() as u64 * 2 > WAV_MAX_DATA {
            return Err(Error::msg(
                "Il file WAV supererebbe i 4 GB: usa l'MP3 o dividi il testo.",
            ));
        }
        let bytes: Vec<u8> = samples
            .iter()
            .flat_map(|&s| to_i16(s).to_le_bytes())
            .collect();
        self.file.write_all(&bytes)?;
        self.data_bytes += bytes.len() as u64;
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        let data = self.data_bytes as u32;
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&(data + 36).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&data.to_le_bytes())?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok(())
    }
}

// ── MP3 ─────────────────────────────────────────────────────────────────

/// La frequenza dell'MP3: il codificatore di Windows (MPEG-1 Layer III)
/// accetta solo 32, 44,1 e 48 kHz, quindi le altre si ricampionano verso la
/// più vicina "parente" (22.050 → 44.100, 16.000 e 24.000 → 48.000).
pub fn mp3_rate(rate: u32) -> u32 {
    match rate {
        32_000 | 44_100 | 48_000 => rate,
        r if r > 0 && 44_100 % r == 0 => 44_100,
        r if r > 0 && 48_000 % r == 0 => 48_000,
        _ => 44_100,
    }
}

pub struct Mp3Writer {
    resampler: Resampler,
    buffer: Vec<f32>,
    inner: imp::Encoder,
}

impl Mp3Writer {
    pub fn create(path: &Path, rate: u32) -> Result<Self> {
        let target = mp3_rate(rate);
        Ok(Self {
            resampler: Resampler::new(rate, target),
            buffer: Vec::new(),
            inner: imp::Encoder::create(path, target, MP3_BITRATE)?,
        })
    }
}

impl AudioWriter for Mp3Writer {
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        self.buffer.clear();
        self.resampler.push(samples, &mut self.buffer);
        self.inner.write(&self.buffer)
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        self.buffer.clear();
        self.resampler.finish(&mut self.buffer);
        self.inner.write(&self.buffer)?;
        self.inner.finish()
    }
}

/// Il messaggio quando Windows non ha il codificatore MP3.
pub const NOTICE_NO_MP3: &str = "Windows non ha il codificatore MP3 (Media Foundation): nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative). Intanto puoi salvare in WAV.";

#[cfg(windows)]
mod imp {
    //! Media Foundation caricata con `libloading`, non collegata: nelle
    //! edizioni "N" di Windows senza Media Feature Pack `mfplat.dll` manca, e
    //! un collegamento diretto impedirebbe all'app di partire.

    use std::ffi::c_void;
    use std::path::Path;

    use libloading::Library;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter,
        MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
        MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_TRANSCODE_CONTAINERTYPE, MF_VERSION, MFAudioFormat_MP3, MFAudioFormat_PCM,
        MFMediaType_Audio, MFSTARTUP_NOSOCKET, MFTranscodeContainerType_MP3,
    };
    use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR};

    use super::{NOTICE_NO_MP3, to_i16};
    use crate::error::{Error, Result};

    type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type ShutdownFn = unsafe extern "system" fn() -> HRESULT;
    type CreateFn = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type CreateAttributesFn = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
    type CreateBufferFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
    type CreateWriterFn =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

    /// Quanto audio va in ogni campione per il codificatore: mezzo secondo.
    const SAMPLE_SECS: f64 = 0.5;

    fn mf(what: &str, e: windows::core::Error) -> Error {
        Error::msg(format!("codifica MP3 ({what}): {}", e.message()))
    }

    fn check(what: &str, hr: HRESULT) -> Result<()> {
        hr.ok().map_err(|e| mf(what, e))
    }

    /// Le funzioni libere di Media Foundation, caricate a mano.
    struct Api {
        shutdown: ShutdownFn,
        create_media_type: CreateFn,
        create_sample: CreateFn,
        create_attributes: CreateAttributesFn,
        create_buffer: CreateBufferFn,
        create_writer: CreateWriterFn,
    }

    impl Api {
        fn create<T: Interface>(
            what: &str,
            f: impl FnOnce(*mut *mut c_void) -> HRESULT,
        ) -> Result<T> {
            let mut raw = std::ptr::null_mut();
            check(what, f(&mut raw))?;
            if raw.is_null() {
                return Err(Error::msg(format!("codifica MP3 ({what}): nessun oggetto")));
            }
            // SAFETY: la funzione ha appena consegnato un riferimento valido
            // del tipo richiesto, di cui diventiamo proprietari.
            Ok(unsafe { T::from_raw(raw) })
        }
    }

    pub struct Encoder {
        // L'ordine conta: le interfacce si rilasciano prima di chiudere
        // Media Foundation e scaricare le librerie.
        writer: Option<IMFSinkWriter>,
        stream: u32,
        rate: u32,
        written: u64,
        api: Api,
        _readwrite: Library,
        _plat: Library,
    }

    impl Encoder {
        pub fn create(path: &Path, rate: u32, bitrate: u32) -> Result<Self> {
            // SAFETY: librerie di sistema di Windows, cercate solo in System32.
            let plat = unsafe { load("mfplat.dll") }?;
            let readwrite = unsafe { load("mfreadwrite.dll") }?;
            // SAFETY: le firme ricalcano quelle di mfapi.h e mfreadwrite.h.
            let api = unsafe {
                let startup: StartupFn = *plat.get(b"MFStartup\0").map_err(missing)?;
                let api = Api {
                    shutdown: *plat.get(b"MFShutdown\0").map_err(missing)?,
                    create_media_type: *plat.get(b"MFCreateMediaType\0").map_err(missing)?,
                    create_sample: *plat.get(b"MFCreateSample\0").map_err(missing)?,
                    create_attributes: *plat.get(b"MFCreateAttributes\0").map_err(missing)?,
                    create_buffer: *plat.get(b"MFCreateMemoryBuffer\0").map_err(missing)?,
                    create_writer: *readwrite
                        .get(b"MFCreateSinkWriterFromURL\0")
                        .map_err(missing)?,
                };
                check("avvio", startup(MF_VERSION, MFSTARTUP_NOSOCKET))?;
                api
            };
            let mut encoder = Self {
                writer: None,
                stream: 0,
                rate,
                written: 0,
                api,
                _readwrite: readwrite,
                _plat: plat,
            };
            encoder.open(path, bitrate)?;
            Ok(encoder)
        }

        fn open(&mut self, path: &Path, bitrate: u32) -> Result<()> {
            let api = &self.api;
            // SAFETY: chiamate COM su oggetti appena creati e validi.
            unsafe {
                // Il contenitore si dice esplicitamente: il file ha l'estensione
                // `.part` finché non è finito.
                let attributes: IMFAttributes =
                    Api::create("attributi", |p| (api.create_attributes)(p, 2))?;
                attributes
                    .SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MP3)
                    .map_err(|e| mf("attributi", e))?;
                let url = HSTRING::from(path.as_os_str());
                let writer: IMFSinkWriter = Api::create("file", |p| {
                    (api.create_writer)(
                        PCWSTR(url.as_ptr()),
                        std::ptr::null_mut(),
                        attributes.as_raw(),
                        p,
                    )
                })?;

                let output: IMFMediaType = Api::create("formato", |p| (api.create_media_type)(p))?;
                set_audio(&output, &MFAudioFormat_MP3, self.rate)?;
                output
                    .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bitrate / 8)
                    .map_err(|e| mf("formato", e))?;
                // Un errore qui vuol dire che il codificatore non c'è o non
                // accetta il formato: il messaggio lo spiega.
                let stream = writer.AddStream(&output).map_err(|e| {
                    crate::log::error(format!("MP3: AddStream: {}", e.message()));
                    Error::msg(NOTICE_NO_MP3)
                })?;

                let input: IMFMediaType = Api::create("formato", |p| (api.create_media_type)(p))?;
                set_audio(&input, &MFAudioFormat_PCM, self.rate)?;
                let pcm = || -> windows::core::Result<()> {
                    input.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
                    input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, self.rate * 2)
                };
                pcm().map_err(|e| mf("formato", e))?;
                writer
                    .SetInputMediaType(stream, &input, None)
                    .map_err(|e| {
                        crate::log::error(format!("MP3: SetInputMediaType: {}", e.message()));
                        Error::msg(NOTICE_NO_MP3)
                    })?;
                writer.BeginWriting().map_err(|e| mf("inizio", e))?;
                self.writer = Some(writer);
                self.stream = stream;
            }
            Ok(())
        }

        pub fn write(&mut self, samples: &[f32]) -> Result<()> {
            let per_sample = (f64::from(self.rate) * SAMPLE_SECS) as usize;
            for piece in samples.chunks(per_sample.max(1)) {
                self.write_piece(piece)?;
            }
            Ok(())
        }

        fn write_piece(&mut self, samples: &[f32]) -> Result<()> {
            let Some(writer) = self.writer.as_ref() else {
                return Err(Error::msg("codifica MP3: il file è già chiuso"));
            };
            let api = &self.api;
            let bytes = (samples.len() * 2) as u32;
            // SAFETY: il buffer è bloccato mentre ci si scrive e ha almeno
            // `bytes` byte, perché è stato creato di quella grandezza.
            unsafe {
                let buffer: IMFMediaBuffer =
                    Api::create("memoria", |p| (api.create_buffer)(bytes, p))?;
                let mut data = std::ptr::null_mut();
                buffer
                    .Lock(&mut data, None, None)
                    .map_err(|e| mf("memoria", e))?;
                let out = std::slice::from_raw_parts_mut(data.cast::<i16>(), samples.len());
                for (o, &s) in out.iter_mut().zip(samples) {
                    *o = to_i16(s);
                }
                buffer.Unlock().map_err(|e| mf("memoria", e))?;
                buffer
                    .SetCurrentLength(bytes)
                    .map_err(|e| mf("memoria", e))?;
                let sample: IMFSample = Api::create("campione", |p| (api.create_sample)(p))?;
                sample.AddBuffer(&buffer).map_err(|e| mf("campione", e))?;
                // Tempi in unità da 100 ns.
                let rate = u64::from(self.rate);
                let start = self.written * 10_000_000 / rate;
                let end = (self.written + samples.len() as u64) * 10_000_000 / rate;
                sample
                    .SetSampleTime(start as i64)
                    .map_err(|e| mf("campione", e))?;
                sample
                    .SetSampleDuration((end - start) as i64)
                    .map_err(|e| mf("campione", e))?;
                writer
                    .WriteSample(self.stream, &sample)
                    .map_err(|e| mf("scrittura", e))?;
            }
            self.written += samples.len() as u64;
            Ok(())
        }

        pub fn finish(&mut self) -> Result<()> {
            if let Some(writer) = self.writer.take() {
                // SAFETY: chiamata COM su un oggetto valido.
                unsafe { writer.Finalize() }.map_err(|e| mf("chiusura", e))?;
            }
            Ok(())
        }
    }

    impl Drop for Encoder {
        fn drop(&mut self) {
            self.writer = None;
            // SAFETY: un `MFShutdown` per ogni `MFStartup` riuscito.
            let _ = unsafe { (self.api.shutdown)() };
        }
    }

    fn set_audio(media: &IMFMediaType, subtype: &GUID, rate: u32) -> Result<()> {
        // SAFETY: chiamate COM su un oggetto valido.
        unsafe {
            let set = || -> windows::core::Result<()> {
                media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                media.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                media.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                media.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)
            };
            set().map_err(|e| mf("formato", e))
        }
    }

    /// Carica una libreria di sistema da System32.
    unsafe fn load(name: &str) -> Result<Library> {
        // SAFETY: `load_with_flags` con LOAD_LIBRARY_SEARCH_SYSTEM32 cerca solo
        // in System32: nessuna DLL omonima accanto all'app viene caricata.
        unsafe {
            libloading::os::windows::Library::load_with_flags(
                name,
                libloading::os::windows::LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .map(Library::from)
        .map_err(|e| {
            crate::log::error(format!("MP3: {name} non caricata: {e}"));
            Error::msg(NOTICE_NO_MP3)
        })
    }

    fn missing(e: libloading::Error) -> Error {
        crate::log::error(format!("MP3: funzione di Media Foundation mancante: {e}"));
        Error::msg(NOTICE_NO_MP3)
    }
}

#[cfg(not(windows))]
mod imp {
    //! Codifica MP3 su Linux tramite `libmp3lame.so.0` del sistema, caricata
    //! dinamicamente (ADR 0039): nessuna dipendenza obbligatoria di link, così
    //! l'app parte su qualsiasi distribuzione; se `libmp3lame` manca si avvisa
    //! e resta disponibile il formato WAV.

    use std::ffi::{c_int, c_uchar, c_void};
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::path::Path;

    use libloading::Library;

    use super::to_i16;
    use crate::error::{Error, Result};

    const NOTICE_NO_LAME: &str = "Manca la libreria MP3 di sistema (libmp3lame): installa il pacchetto lame/libmp3lame della tua distribuzione, oppure salva in WAV.";

    type InitFn = unsafe extern "C" fn() -> *mut c_void;
    type CloseFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type SetIntFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
    type InitParamsFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type EncodeBufferFn = unsafe extern "C" fn(
        *mut c_void,
        *const i16,
        *const i16,
        c_int,
        *mut c_uchar,
        c_int,
    ) -> c_int;
    type EncodeFlushFn = unsafe extern "C" fn(*mut c_void, *mut c_uchar, c_int) -> c_int;

    pub struct Encoder {
        gfp: *mut c_void,
        close: CloseFn,
        encode: EncodeBufferFn,
        flush: EncodeFlushFn,
        file: BufWriter<File>,
        pcm: Vec<i16>,
        out: Vec<u8>,
        finished: bool,
        _lib: Library,
    }

    impl Encoder {
        pub fn create(path: &Path, rate: u32, bitrate: u32) -> Result<Self> {
            // SAFETY: si carica la libreria condivisa `libmp3lame` del sistema;
            // le firme corrispondono all'ABI stabile di `lame/lame.h`.
            let lib = unsafe {
                Library::new("libmp3lame.so.0")
                    .or_else(|_| Library::new("libmp3lame.so"))
                    .map_err(|e| {
                        crate::log::warn(format!("MP3: libmp3lame non caricata: {e}"));
                        Error::msg(NOTICE_NO_LAME)
                    })?
            };
            let missing = |e: libloading::Error| {
                crate::log::error(format!("MP3: funzione libmp3lame mancante: {e}"));
                Error::msg(NOTICE_NO_LAME)
            };
            let (
                init,
                close,
                set_channels,
                set_in_rate,
                set_out_rate,
                set_brate,
                set_mode,
                init_params,
                encode,
                flush,
            ) = unsafe {
                (
                    *lib.get::<InitFn>(b"lame_init\0").map_err(missing)?,
                    *lib.get::<CloseFn>(b"lame_close\0").map_err(missing)?,
                    *lib.get::<SetIntFn>(b"lame_set_num_channels\0")
                        .map_err(missing)?,
                    *lib.get::<SetIntFn>(b"lame_set_in_samplerate\0")
                        .map_err(missing)?,
                    *lib.get::<SetIntFn>(b"lame_set_out_samplerate\0")
                        .map_err(missing)?,
                    *lib.get::<SetIntFn>(b"lame_set_brate\0").map_err(missing)?,
                    *lib.get::<SetIntFn>(b"lame_set_mode\0").map_err(missing)?,
                    *lib.get::<InitParamsFn>(b"lame_init_params\0")
                        .map_err(missing)?,
                    *lib.get::<EncodeBufferFn>(b"lame_encode_buffer\0")
                        .map_err(missing)?,
                    *lib.get::<EncodeFlushFn>(b"lame_encode_flush\0")
                        .map_err(missing)?,
                )
            };
            let gfp = unsafe { init() };
            if gfp.is_null() {
                return Err(Error::msg("codifica MP3: inizializzazione non riuscita"));
            }
            // MONO = 3 in `MPEG_mode` di lame.h; bitrate in kbps.
            let ok = unsafe {
                set_channels(gfp, 1) >= 0
                    && set_in_rate(gfp, rate as c_int) >= 0
                    && set_out_rate(gfp, rate as c_int) >= 0
                    && set_brate(gfp, (bitrate / 1000).max(32) as c_int) >= 0
                    && set_mode(gfp, 3) >= 0
                    && init_params(gfp) >= 0
            };
            if !ok {
                unsafe { close(gfp) };
                return Err(Error::msg(
                    "codifica MP3: parametri non accettati da libmp3lame",
                ));
            }
            let file = match File::create(path) {
                Ok(f) => BufWriter::new(f),
                Err(e) => {
                    unsafe { close(gfp) };
                    return Err(e.into());
                }
            };
            Ok(Self {
                gfp,
                close,
                encode,
                flush,
                file,
                pcm: Vec::new(),
                out: Vec::new(),
                finished: false,
                _lib: lib,
            })
        }

        pub fn write(&mut self, samples: &[f32]) -> Result<()> {
            if samples.is_empty() {
                return Ok(());
            }
            let chunk_size = (self.rate as usize / 2).max(1024);
            for slice in samples.chunks(chunk_size) {
                self.pcm.clear();
                self.pcm.extend(slice.iter().map(|&s| to_i16(s)));
                // Dimensione consigliata da lame.h: 1.25 * nsamples + 7200.
                let need = self.pcm.len() + self.pcm.len() / 4 + 7200;
                if self.out.len() < need {
                    self.out.resize(need, 0);
                }
                // SAFETY: `gfp`, `pcm` e `out` sono validi e dimensionati.
                let written = unsafe {
                    (self.encode)(
                        self.gfp,
                        self.pcm.as_ptr(),
                        std::ptr::null(),
                        self.pcm.len() as c_int,
                        self.out.as_mut_ptr(),
                        self.out.len() as c_int,
                    )
                };
                if written < 0 {
                    return Err(Error::msg(format!(
                        "codifica MP3: errore libmp3lame ({written})"
                    )));
                }
                self.file.write_all(&self.out[..written as usize])?;
            }
            Ok(())
        }

        pub fn finish(&mut self) -> Result<()> {
            if self.finished {
                return Ok(());
            }
            self.finished = true;
            if self.out.len() < 8192 {
                self.out.resize(8192, 0);
            }
            // SAFETY: `gfp` e `out` sono validi.
            let written =
                unsafe { (self.flush)(self.gfp, self.out.as_mut_ptr(), self.out.len() as c_int) };
            if written < 0 {
                return Err(Error::msg(format!(
                    "codifica MP3: chiusura non riuscita ({written})"
                )));
            }
            self.file.write_all(&self.out[..written as usize])?;
            self.file.flush()?;
            Ok(())
        }
    }

    impl Drop for Encoder {
        fn drop(&mut self) {
            if !self.gfp.is_null() {
                // SAFETY: un solo `lame_close` per `gfp`.
                unsafe { (self.close)(self.gfp) };
                self.gfp = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, secs: f64) -> Vec<f32> {
        (0..(f64::from(rate) * secs) as usize)
            .map(|i| {
                (0.5 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / f64::from(rate)).sin())
                    as f32
            })
            .collect()
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sintesi-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn frequenze_dell_mp3() {
        assert_eq!(mp3_rate(22_050), 44_100);
        assert_eq!(mp3_rate(16_000), 48_000);
        assert_eq!(mp3_rate(24_000), 48_000);
        assert_eq!(mp3_rate(48_000), 48_000);
        assert_eq!(mp3_rate(11_025), 44_100);
        assert_eq!(mp3_rate(17_000), 44_100);
    }

    #[test]
    fn wav_con_le_dimensioni_giuste() {
        let dir = temp("wav");
        let path = dir.join("prova.wav");
        let mut writer = create(&path, AudioFormat::Wav, 22_050).unwrap();
        let audio = sine(22_050, 1.0);
        writer.write(&audio[..10_000]).unwrap();
        writer.write(&audio[10_000..]).unwrap();
        writer.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 44 + audio.len() * 2);
        let (samples, rate) = super::super::windows_tts::parse_wav(&bytes).unwrap();
        assert_eq!(rate, 22_050);
        assert_eq!(samples.len(), audio.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// L'MP3 si scrive in un file `.part` e symphonia lo rilegge della durata giusta.
    #[cfg(windows)]
    #[test]
    fn mp3_con_media_foundation() {
        super::super::windows_tts::init_thread();
        let dir = temp("mp3");
        let part = dir.join("prova.mp3.part");
        let audio = sine(22_050, 3.0);
        let mut writer = create(&part, AudioFormat::Mp3, 22_050).unwrap();
        for piece in audio.chunks(7_000) {
            writer.write(piece).unwrap();
        }
        writer.finish().unwrap();
        let path = dir.join("prova.mp3");
        std::fs::rename(&part, &path).unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        // 3 s a 128 kbps: circa 48 KB.
        assert!((40_000..60_000).contains(&size), "{size} byte");
        let mut secs = 0.0;
        crate::audio::read_chunks(
            &path,
            600,
            || false,
            |_| {},
            |chunk| {
                secs += chunk.duration_secs();
                true
            },
        )
        .unwrap();
        assert!((secs - 3.0).abs() < 0.15, "{secs} s");
        let _ = std::fs::remove_dir_all(dir);
    }
}
