//! Video senza ffmpeg (ADR 0040, fasi 4 e 5): lettura e scrittura dei
//! fotogrammi (AVI MJPEG di `sd-server`, MP4/H.264 con Media Foundation su
//! Windows e `libopenh264` + muxer/demuxer MP4 su Linux caricati con
//! `libloading`, e sequenze di PNG), più taglio a pezzi sovrapposti e fusione
//! per modificare video lunghi senza limiti fissi.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::diffusion::{self, ModelSpec};
use crate::error::{Error, Result};
use crate::picture::{self, Rgba};

/// Messaggio su Windows quando manca Media Foundation (edizioni "N").
pub const NOTICE_NO_MP4_WINDOWS: &str = "Windows non ha il codificatore MP4/H.264 (Media Foundation): nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative). I fotogrammi del video sono stati salvati come sequenza di PNG.";

/// Messaggio su Linux quando manca la libreria H.264 di sistema.
pub const NOTICE_NO_MP4_LINUX: &str = "Manca la libreria H.264 di sistema (libopenh264): installa il pacchetto openh264/libopenh264 della tua distribuzione per salvare i video in MP4. I fotogrammi del video sono stati salvati come sequenza di PNG.";

/// Messaggio quando manca il decodificatore video di sistema.
#[cfg(windows)]
pub const ERROR_NO_DECODE_VIDEO: &str = "Windows non ha Media Foundation per aprire questo video: nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative).";
#[cfg(not(windows))]
pub const ERROR_NO_DECODE_VIDEO: &str = "Manca la libreria H.264 di sistema (libopenh264): installa il pacchetto openh264/libopenh264 della tua distribuzione per aprire e modificare i video MP4.";

/// Limite massimo di dimensione per un file video sorgente letto in memoria (512 MB).
pub const MAX_INPUT_VIDEO_BYTES: u64 = 512 * 1024 * 1024;

/// Metadati principali di un video (letti velocemente senza decodificare tutti
/// i fotogrammi quando possibile).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_count: u32,
    pub duration_secs: f64,
}

/// Un video già decodificato in sequenza di fotogrammi RGBA.
#[derive(Debug, Clone)]
pub struct DecodedVideo {
    pub frames: Vec<Rgba>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// Esito della codifica MP4: distingue la mancanza del codificatore di sistema
/// (per cui si ripiega su una sequenza di PNG) da un errore vero e proprio.
#[derive(Debug)]
pub enum EncodeError {
    Unavailable(String),
    Other(Error),
}

impl From<Error> for EncodeError {
    fn from(e: Error) -> Self {
        Self::Other(e)
    }
}

impl From<std::io::Error> for EncodeError {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e.into())
    }
}

// ── Lettura AVI MJPEG (uscita nativa di `sd-server /sdcpp/v1/vid_gen`) ──

/// Estrae tutti i fotogrammi da un AVI MJPEG (o con fotogrammi PNG) prodotto da
/// `sd-server` / `sd-cli` senza ffmpeg.
pub fn read_avi_frames(bytes: &[u8]) -> Result<Vec<Rgba>> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"AVI " {
        return Err(Error::msg(
            "Il motore non ha restituito un video AVI leggibile.",
        ));
    }
    let mut raw_frames: Vec<&[u8]> = Vec::new();
    collect_avi_chunks(&bytes[12..], false, &mut raw_frames);
    if raw_frames.is_empty() {
        return Err(Error::msg(
            "Il video restituito dal motore non contiene fotogrammi.",
        ));
    }
    let mut frames = Vec::with_capacity(raw_frames.len().min(4096));
    let mut total_rgba_bytes: usize = 0;
    const MAX_DECODED_VIDEO_BYTES: usize = 1536 * 1024 * 1024;
    for chunk in raw_frames {
        let frame = picture::decode(chunk)?;
        total_rgba_bytes = total_rgba_bytes.saturating_add(frame.pixels.len());
        if total_rgba_bytes > MAX_DECODED_VIDEO_BYTES {
            return Err(Error::msg(
                "Il video decodificato richiede troppa memoria: usa una clip più corta o più piccola.",
            ));
        }
        frames.push(frame);
    }
    Ok(frames)
}

fn collect_avi_chunks<'a>(data: &'a [u8], in_movi: bool, out: &mut Vec<&'a [u8]>) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        pos += 8;
        let end = pos.saturating_add(size).min(data.len());
        let payload = &data[pos..end];
        if id == b"LIST" && payload.len() >= 4 {
            let list_type = &payload[0..4];
            let child_in_movi = in_movi || list_type == b"movi";
            if child_in_movi {
                collect_avi_chunks(&payload[4..], true, out);
            }
        } else if in_movi
            && !payload.is_empty()
            && matches!(&id[2..4], b"dc" | b"db")
            && (picture::is_jpeg(payload) || picture::is_png(payload))
        {
            out.push(payload);
        }
        // I blocchi RIFF sono allineati a 2 byte.
        pos = end.saturating_add(size & 1);
    }
}

// ── Dimensioni da un MP4 (per i video scaricati dal cloud) ──────────────

/// Legge larghezza e altezza di un file MP4 dai box `stsd` (`avc1`/`hvc1`/…)
/// o `tkhd`, senza decodificare il video.
pub fn mp4_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    find_mp4_dims(bytes)
}

fn find_mp4_dims(data: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 0usize;
    let mut tkhd_dims: Option<(u32, u32)> = None;
    while pos + 8 <= data.len() {
        let raw_size =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as u64;
        let box_type = &data[pos + 4..pos + 8];
        let (header, size) = if raw_size == 1 {
            if pos + 16 > data.len() {
                break;
            }
            let ext = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().ok()?);
            (16usize, ext)
        } else if raw_size == 0 {
            (8usize, (data.len() - pos) as u64)
        } else {
            (8usize, raw_size)
        };
        if size < header as u64 {
            break;
        }
        let end = (pos as u64).saturating_add(size).min(data.len() as u64) as usize;
        let body = &data[pos + header..end];
        match box_type {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                if let Some(d) = find_mp4_dims(body) {
                    return Some(d);
                }
            }
            b"stsd" if body.len() >= 16 => {
                // version(1) + flags(3) + entry_count(4) + visual sample entry
                let entry = &body[8..];
                if entry.len() >= 36 {
                    let kind = &entry[4..8];
                    if matches!(
                        kind,
                        b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"vp09" | b"av01"
                    ) {
                        let w = u32::from(u16::from_be_bytes([entry[32], entry[33]]));
                        let h = u32::from(u16::from_be_bytes([entry[34], entry[35]]));
                        if w > 0 && h > 0 {
                            return Some((w, h));
                        }
                    }
                }
            }
            b"tkhd" if body.len() >= 84 => {
                let version = body[0];
                let dims_off = if version == 1 { 88 } else { 76 };
                if body.len() >= dims_off + 8 {
                    let w = u32::from_be_bytes(body[dims_off..dims_off + 4].try_into().ok()?) >> 16;
                    let h =
                        u32::from_be_bytes(body[dims_off + 4..dims_off + 8].try_into().ok()?) >> 16;
                    if w > 0 && h > 0 {
                        tkhd_dims = Some((w, h));
                    }
                }
            }
            _ => {}
        }
        pos = end;
    }
    tkhd_dims
}

// ── Lettura video (MP4/MOV, AVI MJPEG, sequenza PNG) ────────────────────

/// Elenca i file PNG ordinati in una cartella di sequenza di fotogrammi.
fn png_sequence_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(Error::msg(
            "La cartella scelta non contiene fotogrammi PNG.",
        ));
    }
    Ok(files)
}

/// Legge i metadati di un AVI MJPEG (dimensioni, fps, numero di fotogrammi).
fn probe_avi(bytes: &[u8]) -> Result<VideoInfo> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"AVI " {
        return Err(Error::msg("Il file non è un video AVI valido."));
    }
    let mut fps = 24u32;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut header_frames = 0u32;
    find_avi_avih(
        &bytes[12..],
        &mut fps,
        &mut width,
        &mut height,
        &mut header_frames,
    );
    let mut raw_frames: Vec<&[u8]> = Vec::new();
    collect_avi_chunks(&bytes[12..], false, &mut raw_frames);
    let frame_count = if !raw_frames.is_empty() {
        raw_frames.len() as u32
    } else {
        header_frames
    };
    if frame_count == 0 {
        return Err(Error::msg("Il video AVI non contiene fotogrammi."));
    }
    if (width == 0 || height == 0)
        && let Some(first) = raw_frames.first()
        && let Ok((w, h)) = picture::size_of(first)
    {
        width = w;
        height = h;
    }
    Ok(VideoInfo {
        width,
        height,
        fps: fps.clamp(1, 120),
        frame_count,
        duration_secs: f64::from(frame_count) / f64::from(fps.clamp(1, 120)),
    })
}

fn find_avi_avih(
    data: &[u8],
    fps: &mut u32,
    width: &mut u32,
    height: &mut u32,
    total_frames: &mut u32,
) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        pos += 8;
        let end = pos.saturating_add(size).min(data.len());
        let payload = &data[pos..end];
        if id == b"LIST" && payload.len() >= 4 {
            find_avi_avih(&payload[4..], fps, width, height, total_frames);
        } else if id == b"avih" && payload.len() >= 40 {
            let us_per_frame = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
            if us_per_frame > 0 {
                *fps = ((1_000_000.0 / f64::from(us_per_frame)).round() as u32).clamp(1, 120);
            }
            *total_frames =
                u32::from_le_bytes([payload[16], payload[17], payload[18], payload[19]]);
            *width = u32::from_le_bytes([payload[32], payload[33], payload[34], payload[35]]);
            *height = u32::from_le_bytes([payload[36], payload[37], payload[38], payload[39]]);
            return;
        }
        pos = end.saturating_add(size & 1);
    }
}

/// Dati estratti dalla traccia video H.264 di un file MP4/MOV (ISO-BMFF).
#[derive(Debug, Clone)]
pub(crate) struct Mp4Track {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_secs: f64,
    pub nal_len_size: usize,
    pub sps: Vec<Vec<u8>>,
    pub pps: Vec<Vec<u8>>,
    /// `(offset_nel_file, lunghezza)` di ogni campione H.264 in ordine.
    pub samples: Vec<(usize, usize)>,
}

/// Analizza i box ISO-BMFF di un MP4/MOV e restituisce le informazioni della
/// prima traccia video (`vide`), con gli offset dei campioni H.264 se `avcC` è presente.
pub(crate) fn parse_mp4_video_track(bytes: &[u8]) -> Option<Mp4Track> {
    let mut track = None;
    walk_mp4_moov(bytes, &mut track);
    track
}

fn walk_mp4_moov(data: &[u8], out: &mut Option<Mp4Track>) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some((box_type, body, next)) = next_mp4_box(data, pos) else {
            break;
        };
        if box_type == b"moov" {
            walk_mp4_traks(body, out);
            if out.is_some() {
                return;
            }
        }
        pos = next;
    }
}

fn walk_mp4_traks(moov: &[u8], out: &mut Option<Mp4Track>) {
    let mut pos = 0usize;
    while pos + 8 <= moov.len() {
        let Some((box_type, body, next)) = next_mp4_box(moov, pos) else {
            break;
        };
        if box_type == b"trak"
            && let Some(parsed) = parse_single_trak(body)
        {
            *out = Some(parsed);
            return;
        }
        pos = next;
    }
}

fn next_mp4_box(data: &[u8], pos: usize) -> Option<(&[u8], &[u8], usize)> {
    if pos + 8 > data.len() {
        return None;
    }
    let raw_size =
        u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as u64;
    let box_type = &data[pos + 4..pos + 8];
    let (header, size) = if raw_size == 1 {
        if pos + 16 > data.len() {
            return None;
        }
        let ext = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().ok()?);
        (16usize, ext)
    } else if raw_size == 0 {
        (8usize, (data.len() - pos) as u64)
    } else {
        (8usize, raw_size)
    };
    if size < header as u64 {
        return None;
    }
    let end = (pos as u64).saturating_add(size).min(data.len() as u64) as usize;
    Some((box_type, &data[pos + header..end], end))
}

#[derive(Default)]
struct RawTrak {
    is_video: bool,
    width: u32,
    height: u32,
    tkhd_w: u32,
    tkhd_h: u32,
    timescale: u32,
    mdhd_duration: u64,
    stts: Vec<(u32, u32)>,
    sample_sizes: Vec<u32>,
    uniform_sample_size: u32,
    sample_count: u32,
    stsc: Vec<(u32, u32)>,
    chunk_offsets: Vec<u64>,
    nal_len_size: usize,
    sps: Vec<Vec<u8>>,
    pps: Vec<Vec<u8>>,
}

fn parse_single_trak(trak: &[u8]) -> Option<Mp4Track> {
    let mut raw = RawTrak::default();
    collect_trak_boxes(trak, &mut raw);
    if !raw.is_video {
        return None;
    }
    let width = if raw.width > 0 { raw.width } else { raw.tkhd_w };
    let height = if raw.height > 0 {
        raw.height
    } else {
        raw.tkhd_h
    };
    if width == 0 || height == 0 {
        return None;
    }
    let total_samples = if !raw.sample_sizes.is_empty() {
        raw.sample_sizes.len() as u32
    } else {
        raw.sample_count
    };
    const MAX_VIDEO_SAMPLES: u32 = 200_000;
    if total_samples == 0 || total_samples > MAX_VIDEO_SAMPLES {
        return None;
    }
    let total_ticks: u64 = raw
        .stts
        .iter()
        .map(|&(count, delta)| u64::from(count) * u64::from(delta))
        .sum();
    let ticks = if total_ticks > 0 {
        total_ticks
    } else {
        raw.mdhd_duration
    };
    let (fps, duration_secs) = if raw.timescale > 0 && ticks > 0 {
        let secs = ticks as f64 / f64::from(raw.timescale);
        let rate = if secs > 0.0 {
            ((f64::from(total_samples) / secs).round() as u32).clamp(1, 120)
        } else {
            24
        };
        (rate, secs)
    } else {
        (24, f64::from(total_samples) / 24.0)
    };

    // Ricostruisce `(offset, length)` di ogni campione da `stsc`, `stco`/`co64` e `stsz`.
    let mut samples = Vec::with_capacity((total_samples as usize).min(16_384));
    if !raw.chunk_offsets.is_empty() && !raw.stsc.is_empty() {
        let mut sample_idx = 0usize;
        for (chunk_idx, &chunk_offset) in raw.chunk_offsets.iter().enumerate() {
            let chunk_num = (chunk_idx + 1) as u32;
            let mut per_chunk = raw.stsc[0].1;
            for &(first_chunk, spc) in &raw.stsc {
                if chunk_num >= first_chunk {
                    per_chunk = spc;
                } else {
                    break;
                }
            }
            let mut off = chunk_offset as usize;
            for _ in 0..per_chunk {
                if sample_idx >= total_samples as usize {
                    break;
                }
                let len = if raw.uniform_sample_size > 0 {
                    raw.uniform_sample_size as usize
                } else {
                    *raw.sample_sizes.get(sample_idx).unwrap_or(&0) as usize
                };
                samples.push((off, len));
                off = off.saturating_add(len);
                sample_idx += 1;
            }
        }
    }

    Some(Mp4Track {
        width,
        height,
        fps,
        duration_secs,
        nal_len_size: raw.nal_len_size.clamp(1, 4),
        sps: raw.sps,
        pps: raw.pps,
        samples,
    })
}

fn collect_trak_boxes(data: &[u8], raw: &mut RawTrak) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let Some((box_type, body, next)) = next_mp4_box(data, pos) else {
            break;
        };
        match box_type {
            b"mdia" | b"minf" | b"stbl" => collect_trak_boxes(body, raw),
            b"hdlr" if body.len() >= 12 => {
                if &body[8..12] == b"vide" {
                    raw.is_video = true;
                }
            }
            b"tkhd" if body.len() >= 84 => {
                let version = body[0];
                let off = if version == 1 { 88 } else { 76 };
                if body.len() >= off + 8 {
                    raw.tkhd_w =
                        u32::from_be_bytes(body[off..off + 4].try_into().unwrap_or([0; 4])) >> 16;
                    raw.tkhd_h =
                        u32::from_be_bytes(body[off + 4..off + 8].try_into().unwrap_or([0; 4]))
                            >> 16;
                }
            }
            b"mdhd" if body.len() >= 24 => {
                let version = body[0];
                if version == 1 && body.len() >= 36 {
                    raw.timescale = u32::from_be_bytes(body[20..24].try_into().unwrap_or([0; 4]));
                    raw.mdhd_duration =
                        u64::from_be_bytes(body[24..32].try_into().unwrap_or([0; 8]));
                } else if version == 0 {
                    raw.timescale = u32::from_be_bytes(body[12..16].try_into().unwrap_or([0; 4]));
                    raw.mdhd_duration = u64::from(u32::from_be_bytes(
                        body[16..20].try_into().unwrap_or([0; 4]),
                    ));
                }
            }
            b"stsd" if body.len() >= 16 => {
                // FullBox(4) + entry_count(4) + VisualSampleEntry
                let entry = &body[8..];
                if entry.len() >= 78 + 8 {
                    let kind = &entry[4..8];
                    if matches!(
                        kind,
                        b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"vp09" | b"av01"
                    ) {
                        raw.width = u32::from(u16::from_be_bytes([entry[32], entry[33]]));
                        raw.height = u32::from(u16::from_be_bytes([entry[34], entry[35]]));
                        // Sotto-box dentro VisualSampleEntry (iniziano al byte 86 dell'entry).
                        if entry.len() > 86 {
                            let mut sub = 86usize;
                            while sub + 8 <= entry.len() {
                                let Some((st, sb, sn)) = next_mp4_box(entry, sub) else {
                                    break;
                                };
                                if st == b"avcC" {
                                    parse_avcc(sb, raw);
                                }
                                sub = sn;
                            }
                        }
                    }
                }
            }
            b"stts" if body.len() >= 8 => {
                let count = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as usize;
                let max = (body.len() - 8) / 8;
                for i in 0..count.min(max) {
                    let at = 8 + i * 8;
                    let c = u32::from_be_bytes(body[at..at + 4].try_into().unwrap_or([0; 4]));
                    let d = u32::from_be_bytes(body[at + 4..at + 8].try_into().unwrap_or([0; 4]));
                    raw.stts.push((c, d));
                }
            }
            b"stsz" if body.len() >= 12 => {
                raw.uniform_sample_size =
                    u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4]));
                raw.sample_count = u32::from_be_bytes(body[8..12].try_into().unwrap_or([0; 4]));
                if raw.uniform_sample_size == 0 {
                    let max = (body.len() - 12) / 4;
                    let n = (raw.sample_count as usize).min(max);
                    raw.sample_sizes.reserve(n);
                    for i in 0..n {
                        let at = 12 + i * 4;
                        raw.sample_sizes.push(u32::from_be_bytes(
                            body[at..at + 4].try_into().unwrap_or([0; 4]),
                        ));
                    }
                }
            }
            b"stsc" if body.len() >= 8 => {
                let count = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as usize;
                let max = (body.len() - 8) / 12;
                for i in 0..count.min(max) {
                    let at = 8 + i * 12;
                    let first = u32::from_be_bytes(body[at..at + 4].try_into().unwrap_or([0; 4]));
                    let spc = u32::from_be_bytes(body[at + 4..at + 8].try_into().unwrap_or([0; 4]));
                    raw.stsc.push((first, spc));
                }
            }
            b"stco" if body.len() >= 8 => {
                let count = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as usize;
                let max = (body.len() - 8) / 4;
                for i in 0..count.min(max) {
                    let at = 8 + i * 4;
                    raw.chunk_offsets.push(u64::from(u32::from_be_bytes(
                        body[at..at + 4].try_into().unwrap_or([0; 4]),
                    )));
                }
            }
            b"co64" if body.len() >= 8 => {
                let count = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as usize;
                let max = (body.len() - 8) / 8;
                for i in 0..count.min(max) {
                    let at = 8 + i * 8;
                    raw.chunk_offsets.push(u64::from_be_bytes(
                        body[at..at + 8].try_into().unwrap_or([0; 8]),
                    ));
                }
            }
            _ => {}
        }
        pos = next;
    }
}

fn parse_avcc(data: &[u8], raw: &mut RawTrak) {
    if data.len() < 7 {
        return;
    }
    raw.nal_len_size = usize::from(data[4] & 0x03) + 1;
    let num_sps = usize::from(data[5] & 0x1F);
    let mut pos = 6usize;
    for _ in 0..num_sps {
        if pos + 2 > data.len() {
            return;
        }
        let len = usize::from(u16::from_be_bytes([data[pos], data[pos + 1]]));
        pos += 2;
        if pos + len > data.len() {
            return;
        }
        raw.sps.push(data[pos..pos + len].to_vec());
        pos += len;
    }
    if pos >= data.len() {
        return;
    }
    let num_pps = usize::from(data[pos]);
    pos += 1;
    for _ in 0..num_pps {
        if pos + 2 > data.len() {
            return;
        }
        let len = usize::from(u16::from_be_bytes([data[pos], data[pos + 1]]));
        pos += 2;
        if pos + len > data.len() {
            return;
        }
        raw.pps.push(data[pos..pos + len].to_vec());
        pos += len;
    }
}

/// Legge dimensioni, fps e durata di un video (MP4, MOV, AVI o cartella di PNG)
/// senza decodificare tutti i fotogrammi quando possibile.
pub fn probe_video(path: &Path) -> Result<VideoInfo> {
    if path.is_dir() {
        let files = png_sequence_files(path)?;
        let head = std::fs::read(&files[0])?;
        let (width, height) = picture::size_of(&head)?;
        let fps = 24;
        let frame_count = files.len() as u32;
        return Ok(VideoInfo {
            width,
            height,
            fps,
            frame_count,
            duration_secs: f64::from(frame_count) / f64::from(fps),
        });
    }
    let meta =
        std::fs::metadata(path).map_err(|_| Error::msg("Il video scelto non esiste più."))?;
    if meta.len() > MAX_INPUT_VIDEO_BYTES {
        return Err(Error::msg(
            "Il file video è più grande di 512 MB: usa una clip più corta.",
        ));
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        return probe_avi(&bytes);
    }
    if let Some(track) = parse_mp4_video_track(&bytes) {
        let frame_count = track.samples.len().max(1) as u32;
        return Ok(VideoInfo {
            width: track.width,
            height: track.height,
            fps: track.fps,
            frame_count,
            duration_secs: track.duration_secs,
        });
    }
    #[cfg(windows)]
    {
        imp::probe_video(path)
    }
    #[cfg(not(windows))]
    {
        Err(Error::msg(
            "Formato video non riconosciuto: usa un file MP4 (H.264), AVI oppure una cartella di fotogrammi PNG.",
        ))
    }
}

/// Decodifica tutti i fotogrammi di un video (MP4/MOV, AVI MJPEG o cartella PNG).
pub fn read_video_frames(path: &Path) -> Result<DecodedVideo> {
    if path.is_dir() {
        let files = png_sequence_files(path)?;
        let mut frames = Vec::with_capacity(files.len().min(4096));
        let mut total_rgba_bytes: usize = 0;
        const MAX_DECODED_VIDEO_BYTES: usize = 1536 * 1024 * 1024;
        for file in files {
            let frame = picture::decode(&std::fs::read(file)?)?;
            total_rgba_bytes = total_rgba_bytes.saturating_add(frame.pixels.len());
            if total_rgba_bytes > MAX_DECODED_VIDEO_BYTES {
                return Err(Error::msg(
                    "La sequenza PNG richiede troppa memoria: usa meno fotogrammi o una risoluzione inferiore.",
                ));
            }
            frames.push(frame);
        }
        let width = frames[0].width;
        let height = frames[0].height;
        return Ok(DecodedVideo {
            frames,
            width,
            height,
            fps: 24,
        });
    }
    let meta =
        std::fs::metadata(path).map_err(|_| Error::msg("Il video scelto non esiste più."))?;
    if meta.len() > MAX_INPUT_VIDEO_BYTES {
        return Err(Error::msg(
            "Il file video è più grande di 512 MB: usa una clip più corta.",
        ));
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        let info = probe_avi(&bytes)?;
        let frames = read_avi_frames(&bytes)?;
        let width = frames[0].width;
        let height = frames[0].height;
        return Ok(DecodedVideo {
            frames,
            width,
            height,
            fps: info.fps,
        });
    }
    imp::decode_video(path, &bytes)
}

// ── Conversione YUV 4:2:0 → RGBA (BT.601 studio swing) ──────────────────

#[inline]
fn yuv_to_rgb(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let c = (i32::from(y) - 16).max(0);
    let d = i32::from(u) - 128;
    let e = i32::from(v) - 128;
    let r = ((298 * c + 409 * e + 128) >> 8).clamp(0, 255) as u8;
    let g = ((298 * c - 100 * d - 208 * e + 128) >> 8).clamp(0, 255) as u8;
    let b = ((298 * c + 516 * d + 128) >> 8).clamp(0, 255) as u8;
    (r, g, b)
}

/// Converte piani I420 (con stride propri) in `Rgba`.
#[cfg(any(not(windows), test))]
pub(crate) fn i420_to_rgba(
    y_plane: &[u8],
    u_plane: &[u8],
    v_plane: &[u8],
    y_stride: usize,
    uv_stride: usize,
    width: u32,
    height: u32,
) -> Rgba {
    let w = width as usize;
    let h = height as usize;
    let mut pixels = vec![255u8; w * h * 4];
    for row in 0..h {
        let y_row = row * y_stride;
        let uv_row = (row / 2) * uv_stride;
        for col in 0..w {
            let y = *y_plane.get(y_row + col).unwrap_or(&16);
            let u = *u_plane.get(uv_row + col / 2).unwrap_or(&128);
            let v = *v_plane.get(uv_row + col / 2).unwrap_or(&128);
            let (r, g, b) = yuv_to_rgb(y, u, v);
            let at = (row * w + col) * 4;
            pixels[at] = r;
            pixels[at + 1] = g;
            pixels[at + 2] = b;
        }
    }
    Rgba {
        width,
        height,
        pixels,
    }
}

/// Converte un buffer NV12 (piano Y seguito da piano UV interlacciato) in `Rgba`.
#[cfg(any(windows, test))]
pub(crate) fn nv12_to_rgba(nv12: &[u8], width: u32, height: u32, stride: usize) -> Rgba {
    let w = width as usize;
    let h = height as usize;
    let uv_base = stride * h;
    let mut pixels = vec![255u8; w * h * 4];
    for row in 0..h {
        let y_row = row * stride;
        let uv_row = uv_base + (row / 2) * stride;
        for col in 0..w {
            let y = *nv12.get(y_row + col).unwrap_or(&16);
            let uv_at = uv_row + (col / 2) * 2;
            let u = *nv12.get(uv_at).unwrap_or(&128);
            let v = *nv12.get(uv_at + 1).unwrap_or(&128);
            let (r, g, b) = yuv_to_rgb(y, u, v);
            let at = (row * w + col) * 4;
            pixels[at] = r;
            pixels[at + 1] = g;
            pixels[at + 2] = b;
        }
    }
    Rgba {
        width,
        height,
        pixels,
    }
}

// ── Taglio a pezzi sovrapposti e fusione (ADR 0040, fase 5) ─────────────

/// Un pezzo di video da lavorare con il modello locale: `start..end` (almeno 5
/// fotogrammi, forma `frame_step * n + 1`) e quanti fotogrammi iniziali si
/// sovrappongono al pezzo precedente per la fusione dolce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoChunk {
    pub start: usize,
    pub end: usize,
    pub overlap_prev: usize,
}

/// Calcola la durata massima (in fotogrammi `frame_step * n + 1`) che entra
/// nella VRAM disponibile su questo PC per `model` a `(width, height)`, senza
/// alcun tetto fisso legato a una scheda in particolare (ADR 0040).
pub fn max_frames_for_memory(
    model: &ModelSpec,
    width: u32,
    height: u32,
    vram_budget: Option<u64>,
    offload: bool,
) -> u32 {
    let defaults = match model.video {
        Some(v) => v,
        None => return 17,
    };
    let step = defaults.frame_step.max(1);
    let max_model = diffusion::align_video_frames(defaults.max_frames.max(step + 1), step);
    let Some(budget) = vram_budget else {
        return diffusion::align_video_frames(defaults.default_frames, step);
    };
    let mut best = step + 1;
    let mut candidate = step + 1;
    while candidate <= max_model {
        let need = diffusion::video_memory_need(model, width, height, candidate);
        let required = if offload {
            need.offload_gpu_bytes
        } else {
            need.tiled_gpu_bytes
        };
        if required <= budget {
            best = candidate;
            candidate += step;
        } else {
            break;
        }
    }
    best
}

/// Suddivide `total_frames` in pezzi di lunghezza `<= max_chunk_frames` (tutti
/// della forma `frame_step * n + 1` e `>= frame_step + 1`), con `overlap`
/// fotogrammi sovrapposti tra un pezzo e il successivo così i tagli non si
/// vedono e non esiste un tetto fisso alla durata modificabile.
pub fn plan_video_chunks(
    total_frames: usize,
    max_chunk_frames: usize,
    overlap: usize,
    frame_step: usize,
) -> Vec<VideoChunk> {
    let step = frame_step.max(1);
    let min_chunk = step + 1;
    if total_frames == 0 {
        return Vec::new();
    }
    let cap =
        diffusion::align_video_frames(max_chunk_frames.max(min_chunk) as u32, step as u32) as usize;
    if total_frames <= cap {
        return vec![VideoChunk {
            start: 0,
            end: total_frames,
            overlap_prev: 0,
        }];
    }
    let overlap = overlap.min(cap.saturating_sub(step)).max(1);
    let stride = (cap - overlap).max(1);
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < total_frames {
        let mut end = (start + cap).min(total_frames);
        if end == total_frames && end - start < cap {
            // L'ultimo pezzo viene arretrato fino a una lunghezza valida `step*n + 1`
            // (al massimo `cap`) aumentando la sovrapposizione con il precedente.
            let raw_len = (end - start).max(min_chunk).min(total_frames);
            let aligned_len = if raw_len >= cap {
                cap
            } else {
                let n = (raw_len.saturating_sub(1)).div_ceil(step).max(1);
                (n * step + 1).min(total_frames)
            };
            start = end.saturating_sub(aligned_len);
        } else {
            end = start + cap;
        }
        let overlap_prev = chunks
            .last()
            .map_or(0, |prev: &VideoChunk| prev.end.saturating_sub(start));
        chunks.push(VideoChunk {
            start,
            end,
            overlap_prev,
        });
        if end >= total_frames {
            break;
        }
        start += stride;
    }
    chunks
}

/// Fonde linearmente due fotogrammi della stessa dimensione (`t = 0` → `a`, `t = 1` → `b`).
pub fn blend_frames(a: &Rgba, b: &Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let b_resized;
    let other = if a.width == b.width && a.height == b.height {
        b
    } else {
        b_resized = picture::resize(b, a.width, a.height);
        &b_resized
    };
    let mut pixels = vec![255u8; a.pixels.len()];
    for i in (0..a.pixels.len()).step_by(4) {
        pixels[i] = (f32::from(a.pixels[i]) * inv + f32::from(other.pixels[i]) * t).round() as u8;
        pixels[i + 1] =
            (f32::from(a.pixels[i + 1]) * inv + f32::from(other.pixels[i + 1]) * t).round() as u8;
        pixels[i + 2] =
            (f32::from(a.pixels[i + 2]) * inv + f32::from(other.pixels[i + 2]) * t).round() as u8;
        pixels[i + 3] = 255;
    }
    Rgba {
        width: a.width,
        height: a.height,
        pixels,
    }
}

/// Unisce i pezzi generati fondendo dolcemente i fotogrammi sovrapposti.
pub fn stitch_chunks(chunks: &[Vec<Rgba>], overlaps: &[usize]) -> Vec<Rgba> {
    let mut out: Vec<Rgba> = Vec::new();
    for (idx, chunk) in chunks.iter().enumerate() {
        if chunk.is_empty() {
            continue;
        }
        let overlap = if idx == 0 {
            0
        } else {
            overlaps
                .get(idx)
                .copied()
                .unwrap_or(0)
                .min(out.len())
                .min(chunk.len())
        };
        if overlap > 0 {
            let base = out.len() - overlap;
            for k in 0..overlap {
                let t = (k as f32 + 1.0) / (overlap as f32 + 1.0);
                out[base + k] = blend_frames(&out[base + k], &chunk[k], t);
            }
        }
        out.extend_from_slice(&chunk[overlap..]);
    }
    out
}

// ── Sequenza di PNG di riserva ──────────────────────────────────────────

/// Salva i fotogrammi come `frame-0001.png`, `frame-0002.png`… nella cartella
/// indicata (riserva quando il codificatore MP4 di sistema manca).
pub fn save_png_sequence(dir: &Path, frames: &[Rgba]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    for (idx, frame) in frames.iter().enumerate() {
        let png = picture::encode_png(frame)?;
        std::fs::write(dir.join(format!("frame-{:04}.png", idx + 1)), png)?;
    }
    Ok(())
}

// ── Conversione RGBA → YUV 4:2:0 (BT.601 studio swing) ──────────────────

/// Arrotonda larghezza e altezza a numeri pari (≥ 2), come richiede H.264 4:2:0.
fn even_dims(width: u32, height: u32) -> (u32, u32) {
    ((width & !1).max(2), (height & !1).max(2))
}

#[inline]
fn rgb_to_yuv(r: i32, g: i32, b: i32) -> (u8, u8, u8) {
    let y = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(16, 235) as u8;
    let u = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
    let v = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
    (y, u, v)
}

#[inline]
fn sample_rgba(frame: &Rgba, x: u32, y: u32) -> (i32, i32, i32) {
    let sx = x.min(frame.width.saturating_sub(1));
    let sy = y.min(frame.height.saturating_sub(1));
    let at = ((sy * frame.width + sx) * 4) as usize;
    (
        i32::from(frame.pixels[at]),
        i32::from(frame.pixels[at + 1]),
        i32::from(frame.pixels[at + 2]),
    )
}

/// Converte un fotogramma RGBA in I420 (piani separati Y, U, V) alle dimensioni
/// pari `(width, height)`.
pub(crate) fn rgba_to_i420(frame: &Rgba, width: u32, height: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let cw = w / 2;
    let ch = h / 2;
    let mut y_plane = vec![0u8; w * h];
    let mut u_plane = vec![0u8; cw * ch];
    let mut v_plane = vec![0u8; cw * ch];
    for row in 0..height {
        for col in 0..width {
            let (r, g, b) = sample_rgba(frame, col, row);
            let (y, _, _) = rgb_to_yuv(r, g, b);
            y_plane[row as usize * w + col as usize] = y;
        }
    }
    for cy in 0..ch {
        let py = (cy * 2) as u32;
        for cx in 0..cw {
            let px = (cx * 2) as u32;
            let (r0, g0, b0) = sample_rgba(frame, px, py);
            let (r1, g1, b1) = sample_rgba(frame, px + 1, py);
            let (r2, g2, b2) = sample_rgba(frame, px, py + 1);
            let (r3, g3, b3) = sample_rgba(frame, px + 1, py + 1);
            let (_, u, v) = rgb_to_yuv(
                (r0 + r1 + r2 + r3 + 2) >> 2,
                (g0 + g1 + g2 + g3 + 2) >> 2,
                (b0 + b1 + b2 + b3 + 2) >> 2,
            );
            u_plane[cy * cw + cx] = u;
            v_plane[cy * cw + cx] = v;
        }
    }
    (y_plane, u_plane, v_plane)
}

/// Converte un fotogramma RGBA in NV12 (piano Y seguito da piano UV
/// interlacciato), formato nativo del codificatore H.264 di Media Foundation.
#[cfg(any(windows, test))]
pub(crate) fn rgba_to_nv12(frame: &Rgba, width: u32, height: u32) -> Vec<u8> {
    let (y, u, v) = rgba_to_i420(frame, width, height);
    let mut out = Vec::with_capacity(y.len() + u.len() + v.len());
    out.extend_from_slice(&y);
    for (&ub, &vb) in u.iter().zip(v.iter()) {
        out.push(ub);
        out.push(vb);
    }
    out
}

/// Bitrate ragionevole per un video H.264 (da 2 a 20 Mbps in base a risoluzione
/// e fotogrammi al secondo).
fn target_bitrate(width: u32, height: u32, fps: u32) -> u32 {
    let bps = (u64::from(width) * u64::from(height) * u64::from(fps.max(1))) / 4;
    bps.clamp(2_000_000, 20_000_000) as u32
}

// ── Muxer MP4 ISO-BMFF per stream H.264 Annex-B ─────────────────────────

/// Un campione video già impacchettato in formato AVCC (prefisso lunghezza 4 B).
#[derive(Debug, Clone)]
pub(crate) struct H264Sample {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

/// Divide un flusso H.264 Annex-B nei singoli NAL unit (senza codice di avvio).
pub(crate) fn split_annex_b(stream: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0usize;
    while i + 3 <= stream.len() {
        if stream[i] == 0 && stream[i + 1] == 0 {
            if stream[i + 2] == 1 {
                starts.push((i, i + 3));
                i += 3;
                continue;
            }
            if i + 4 <= stream.len() && stream[i + 2] == 0 && stream[i + 3] == 1 {
                starts.push((i, i + 4));
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    let mut out = Vec::with_capacity(starts.len());
    for idx in 0..starts.len() {
        let data_start = starts[idx].1;
        let data_end = if idx + 1 < starts.len() {
            starts[idx + 1].0
        } else {
            stream.len()
        };
        if data_end > data_start {
            out.push(&stream[data_start..data_end]);
        }
    }
    out
}

fn box_bytes(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let size = (8 + body.len()) as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

fn full_box(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(4 + body.len());
    inner.push(version);
    inner.extend_from_slice(&flags.to_be_bytes()[1..4]);
    inner.extend_from_slice(body);
    box_bytes(kind, &inner)
}

/// Scrive un file MP4 (ISO-BMFF, `avc1` + `avcC`) valido con i campioni H.264.
pub(crate) fn write_h264_mp4(
    path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    sps: &[u8],
    pps: &[u8],
    samples: &[H264Sample],
) -> Result<()> {
    if samples.is_empty() || sps.len() < 4 || pps.is_empty() {
        return Err(Error::msg(
            "codifica MP4: mancano i fotogrammi o i parametri H.264.",
        ));
    }
    let fps = fps.max(1);
    let timescale: u32 = fps.saturating_mul(1000);
    let sample_delta: u32 = 1000;
    let duration: u32 = (samples.len() as u32).saturating_mul(sample_delta);

    // 1. ftyp
    let mut ftyp_body = Vec::with_capacity(24);
    ftyp_body.extend_from_slice(b"isom");
    ftyp_body.extend_from_slice(&512u32.to_be_bytes());
    ftyp_body.extend_from_slice(b"isomiso2avc1mp41");
    let ftyp = box_bytes(b"ftyp", &ftyp_body);

    // 2. mdat (intestazione 8 byte o 16 se > 4 GB)
    let mdat_payload_len: u64 = samples.iter().map(|s| s.data.len() as u64).sum();
    let mdat_header_len: u64 = if mdat_payload_len + 8 > u64::from(u32::MAX) {
        16
    } else {
        8
    };
    let first_sample_offset: u64 = ftyp.len() as u64 + mdat_header_len;

    // 3. moov
    // mvhd (v0)
    let mut mvhd_body = Vec::with_capacity(96);
    mvhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    mvhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    mvhd_body.extend_from_slice(&timescale.to_be_bytes());
    mvhd_body.extend_from_slice(&duration.to_be_bytes());
    mvhd_body.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate = 1.0
    mvhd_body.extend_from_slice(&0x0100u16.to_be_bytes()); // volume = 1.0
    mvhd_body.extend_from_slice(&[0u8; 10]); // reserved
    for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        mvhd_body.extend_from_slice(&v.to_be_bytes());
    }
    mvhd_body.extend_from_slice(&[0u8; 24]); // pre_defined
    mvhd_body.extend_from_slice(&2u32.to_be_bytes()); // next_track_ID
    let mvhd = full_box(b"mvhd", 0, 0, &mvhd_body);

    // tkhd (v0, flags=3: track enabled & in movie)
    let mut tkhd_body = Vec::with_capacity(80);
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification
    tkhd_body.extend_from_slice(&1u32.to_be_bytes()); // track_ID
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    tkhd_body.extend_from_slice(&duration.to_be_bytes());
    tkhd_body.extend_from_slice(&[0u8; 8]); // reserved
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // layer
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // volume (video = 0)
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // reserved
    for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        tkhd_body.extend_from_slice(&v.to_be_bytes());
    }
    tkhd_body.extend_from_slice(&(width << 16).to_be_bytes());
    tkhd_body.extend_from_slice(&(height << 16).to_be_bytes());
    let tkhd = full_box(b"tkhd", 0, 3, &tkhd_body);

    // mdhd (v0)
    let mut mdhd_body = Vec::with_capacity(20);
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&timescale.to_be_bytes());
    mdhd_body.extend_from_slice(&duration.to_be_bytes());
    mdhd_body.extend_from_slice(&0x55C4u16.to_be_bytes()); // "und"
    mdhd_body.extend_from_slice(&0u16.to_be_bytes());
    let mdhd = full_box(b"mdhd", 0, 0, &mdhd_body);

    // hdlr
    let mut hdlr_body = Vec::with_capacity(33);
    hdlr_body.extend_from_slice(&0u32.to_be_bytes());
    hdlr_body.extend_from_slice(b"vide");
    hdlr_body.extend_from_slice(&[0u8; 12]);
    hdlr_body.extend_from_slice(b"VideoHandler\0");
    let hdlr = full_box(b"hdlr", 0, 0, &hdlr_body);

    // vmhd
    let vmhd = full_box(b"vmhd", 0, 1, &[0u8; 8]);

    // dinf -> dref -> url (self-contained)
    let url_box = full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url_box.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url_box);
    let dref = full_box(b"dref", 0, 0, &dref_body);
    let dinf = box_bytes(b"dinf", &dref);

    // avcC (ISO/IEC 14496-15)
    let mut avcc_body = Vec::with_capacity(11 + sps.len() + pps.len());
    avcc_body.push(1); // configurationVersion
    avcc_body.push(sps[1]); // AVCProfileIndication
    avcc_body.push(sps[2]); // profile_compatibility
    avcc_body.push(sps[3]); // AVCLevelIndication
    avcc_body.push(0xFF); // lengthSizeMinusOne = 3 (4-byte NAL lengths)
    avcc_body.push(0xE1); // numOfSequenceParameterSets = 1
    avcc_body.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    avcc_body.extend_from_slice(sps);
    avcc_body.push(1); // numOfPictureParameterSets = 1
    avcc_body.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    avcc_body.extend_from_slice(pps);
    let avcc = box_bytes(b"avcC", &avcc_body);

    // avc1 visual sample entry
    let mut avc1_body = Vec::with_capacity(78 + avcc.len());
    avc1_body.extend_from_slice(&[0u8; 6]); // reserved
    avc1_body.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    avc1_body.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    avc1_body.extend_from_slice(&(width as u16).to_be_bytes());
    avc1_body.extend_from_slice(&(height as u16).to_be_bytes());
    avc1_body.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
    avc1_body.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution 72 dpi
    avc1_body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    avc1_body.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    avc1_body.extend_from_slice(&[0u8; 32]); // compressorname
    avc1_body.extend_from_slice(&0x0018u16.to_be_bytes()); // depth = 24
    avc1_body.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined = -1
    avc1_body.extend_from_slice(&avcc);
    let avc1 = box_bytes(b"avc1", &avc1_body);

    let mut stsd_body = Vec::with_capacity(4 + avc1.len());
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&avc1);
    let stsd = full_box(b"stsd", 0, 0, &stsd_body);

    // stts
    let mut stts_body = Vec::with_capacity(12);
    stts_body.extend_from_slice(&1u32.to_be_bytes());
    stts_body.extend_from_slice(&(samples.len() as u32).to_be_bytes());
    stts_body.extend_from_slice(&sample_delta.to_be_bytes());
    let stts = full_box(b"stts", 0, 0, &stts_body);

    // stss (keyframe indices, 1-based)
    let keyframes: Vec<u32> = samples
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.keyframe.then_some((i + 1) as u32))
        .collect();
    let stss = if keyframes.is_empty() {
        Vec::new()
    } else {
        let mut stss_body = Vec::with_capacity(4 + keyframes.len() * 4);
        stss_body.extend_from_slice(&(keyframes.len() as u32).to_be_bytes());
        for kf in keyframes {
            stss_body.extend_from_slice(&kf.to_be_bytes());
        }
        full_box(b"stss", 0, 0, &stss_body)
    };

    // stsc (all samples in 1 contiguous chunk)
    let mut stsc_body = Vec::with_capacity(16);
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // entry_count
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    stsc_body.extend_from_slice(&(samples.len() as u32).to_be_bytes()); // samples_per_chunk
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
    let stsc = full_box(b"stsc", 0, 0, &stsc_body);

    // stsz
    let mut stsz_body = Vec::with_capacity(8 + samples.len() * 4);
    stsz_body.extend_from_slice(&0u32.to_be_bytes()); // sample_size = 0 (variable)
    stsz_body.extend_from_slice(&(samples.len() as u32).to_be_bytes());
    for s in samples {
        stsz_body.extend_from_slice(&(s.data.len() as u32).to_be_bytes());
    }
    let stsz = full_box(b"stsz", 0, 0, &stsz_body);

    // stco / co64
    let stco = if first_sample_offset <= u64::from(u32::MAX) {
        let mut body = Vec::with_capacity(8);
        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&(first_sample_offset as u32).to_be_bytes());
        full_box(b"stco", 0, 0, &body)
    } else {
        let mut body = Vec::with_capacity(12);
        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&first_sample_offset.to_be_bytes());
        full_box(b"co64", 0, 0, &body)
    };

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stss);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&stco);
    let stbl = box_bytes(b"stbl", &stbl_body);

    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&vmhd);
    minf_body.extend_from_slice(&dinf);
    minf_body.extend_from_slice(&stbl);
    let minf = box_bytes(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&mdhd);
    mdia_body.extend_from_slice(&hdlr);
    mdia_body.extend_from_slice(&minf);
    let mdia = box_bytes(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&tkhd);
    trak_body.extend_from_slice(&mdia);
    let trak = box_bytes(b"trak", &trak_body);

    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&mvhd);
    moov_body.extend_from_slice(&trak);
    let moov = box_bytes(b"moov", &moov_body);

    // Scrittura su disco.
    let mut file = BufWriter::new(File::create(path)?);
    file.write_all(&ftyp)?;
    if mdat_header_len == 16 {
        file.write_all(&1u32.to_be_bytes())?;
        file.write_all(b"mdat")?;
        file.write_all(&(mdat_payload_len + 16).to_be_bytes())?;
    } else {
        file.write_all(&((mdat_payload_len + 8) as u32).to_be_bytes())?;
        file.write_all(b"mdat")?;
    }
    for sample in samples {
        file.write_all(&sample.data)?;
    }
    file.write_all(&moov)?;
    file.flush()?;
    file.get_ref().sync_all()?;
    Ok(())
}

// ── Codifica MP4/H.264 per piattaforma ──────────────────────────────────

/// Codifica `frames` in un file MP4 H.264 a `fps` fotogrammi al secondo.
/// Funziona anche se `path` ha estensione `.mp4.part`.
pub fn encode_mp4(path: &Path, frames: &[Rgba], fps: u32) -> std::result::Result<(), EncodeError> {
    if frames.is_empty() {
        return Err(EncodeError::Other(Error::msg(
            "Nessun fotogramma da salvare nel video.",
        )));
    }
    let (width, height) = even_dims(frames[0].width, frames[0].height);
    let fps = fps.clamp(1, 120);
    imp::encode_mp4(path, frames, width, height, fps)
}

#[cfg(windows)]
mod imp {
    //! Codifica MP4/H.264 su Windows tramite Media Foundation caricata con
    //! `libloading` da System32 (ADR 0040, stesso schema di `voice/encode.rs`):
    //! nelle edizioni "N" senza Media Feature Pack l'app parte comunque e
    //! ripiega su una sequenza di PNG.

    use std::ffi::c_void;
    use std::path::Path;

    use libloading::Library;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter, IMFSourceReader,
        MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
        MF_PD_DURATION, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION, MFMediaType_Video,
        MFSTARTUP_NOSOCKET, MFTranscodeContainerType_MPEG4, MFVideoFormat_H264, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive,
    };
    use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, PROPVARIANT};

    use super::{
        DecodedVideo, ERROR_NO_DECODE_VIDEO, EncodeError, NOTICE_NO_MP4_WINDOWS, VideoInfo,
        nv12_to_rgba, rgba_to_nv12, target_bitrate,
    };
    use crate::error::{Error, Result};
    use crate::picture::Rgba;

    type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type ShutdownFn = unsafe extern "system" fn() -> HRESULT;
    type CreateFn = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type CreateAttributesFn = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
    type CreateBufferFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
    type CreateWriterFn =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    type CreateReaderFn =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;

    fn pack_u64(hi: u32, lo: u32) -> u64 {
        (u64::from(hi) << 32) | u64::from(lo)
    }

    fn unpack_u64(v: u64) -> (u32, u32) {
        ((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32)
    }

    fn mf(what: &str, e: windows::core::Error) -> EncodeError {
        EncodeError::Other(Error::msg(format!(
            "codifica MP4 ({what}): {}",
            e.message()
        )))
    }

    fn check(what: &str, hr: HRESULT) -> std::result::Result<(), EncodeError> {
        hr.ok().map_err(|e| mf(what, e))
    }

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
        ) -> std::result::Result<T, EncodeError> {
            let mut raw = std::ptr::null_mut();
            check(what, f(&mut raw))?;
            if raw.is_null() {
                return Err(EncodeError::Other(Error::msg(format!(
                    "codifica MP4 ({what}): nessun oggetto"
                ))));
            }
            // SAFETY: Media Foundation ha appena restituito un'interfaccia COM valida.
            Ok(unsafe { T::from_raw(raw) })
        }
    }

    struct Session {
        writer: Option<IMFSinkWriter>,
        api: Api,
        _readwrite: Library,
        _plat: Library,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.writer = None;
            // SAFETY: un `MFShutdown` per ogni `MFStartup` riuscito.
            let _ = unsafe { (self.api.shutdown)() };
        }
    }

    unsafe fn load(name: &str) -> std::result::Result<Library, EncodeError> {
        // SAFETY: librerie di sistema cercate solo in System32.
        unsafe {
            libloading::os::windows::Library::load_with_flags(
                name,
                libloading::os::windows::LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .map(Library::from)
        .map_err(|e| {
            crate::log::warn(format!("MP4: {name} non caricata: {e}"));
            EncodeError::Unavailable(NOTICE_NO_MP4_WINDOWS.to_string())
        })
    }

    fn missing(e: libloading::Error) -> EncodeError {
        crate::log::warn(format!("MP4: funzione Media Foundation mancante: {e}"));
        EncodeError::Unavailable(NOTICE_NO_MP4_WINDOWS.to_string())
    }

    pub fn encode_mp4(
        path: &Path,
        frames: &[Rgba],
        width: u32,
        height: u32,
        fps: u32,
    ) -> std::result::Result<(), EncodeError> {
        // SAFETY: librerie di sistema Windows + firme ufficiali mfapi.h/mfreadwrite.h.
        let plat = unsafe { load("mfplat.dll") }?;
        let readwrite = unsafe { load("mfreadwrite.dll") }?;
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
        let mut session = Session {
            writer: None,
            api,
            _readwrite: readwrite,
            _plat: plat,
        };
        let bitrate = target_bitrate(width, height, fps);
        let frame_duration = (10_000_000u64 / u64::from(fps)) as i64;
        // SAFETY: chiamate COM su oggetti appena creati e validi.
        unsafe {
            let api = &session.api;
            let attributes: IMFAttributes =
                Api::create("attributi", |p| (api.create_attributes)(p, 2))?;
            attributes
                .SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)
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
            let set_out = || -> windows::core::Result<()> {
                output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
                output.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                output.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))?;
                output.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))?;
                output.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
            };
            set_out().map_err(|e| mf("formato", e))?;
            let stream = writer.AddStream(&output).map_err(|e| {
                crate::log::warn(format!("MP4: AddStream H.264: {}", e.message()));
                EncodeError::Unavailable(NOTICE_NO_MP4_WINDOWS.to_string())
            })?;

            let input: IMFMediaType = Api::create("formato", |p| (api.create_media_type)(p))?;
            let set_in = || -> windows::core::Result<()> {
                input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                input.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))?;
                input.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))?;
                input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))?;
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)
            };
            set_in().map_err(|e| mf("formato", e))?;
            writer
                .SetInputMediaType(stream, &input, None)
                .map_err(|e| {
                    crate::log::warn(format!("MP4: SetInputMediaType NV12: {}", e.message()));
                    EncodeError::Unavailable(NOTICE_NO_MP4_WINDOWS.to_string())
                })?;
            writer.BeginWriting().map_err(|e| mf("inizio", e))?;
            session.writer = Some(writer);

            for (index, frame) in frames.iter().enumerate() {
                let nv12 = rgba_to_nv12(frame, width, height);
                let len = nv12.len() as u32;
                let buffer: IMFMediaBuffer =
                    Api::create("memoria", |p| (api.create_buffer)(len, p))?;
                let mut data = std::ptr::null_mut();
                buffer
                    .Lock(&mut data, None, None)
                    .map_err(|e| mf("memoria", e))?;
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), data, nv12.len());
                buffer.Unlock().map_err(|e| mf("memoria", e))?;
                buffer.SetCurrentLength(len).map_err(|e| mf("memoria", e))?;
                let sample: IMFSample = Api::create("campione", |p| (api.create_sample)(p))?;
                sample.AddBuffer(&buffer).map_err(|e| mf("campione", e))?;
                let start = (index as i64).saturating_mul(frame_duration);
                sample.SetSampleTime(start).map_err(|e| mf("campione", e))?;
                sample
                    .SetSampleDuration(frame_duration)
                    .map_err(|e| mf("campione", e))?;
                session
                    .writer
                    .as_ref()
                    .expect("appena aperto")
                    .WriteSample(stream, &sample)
                    .map_err(|e| mf("scrittura", e))?;
            }
            if let Some(writer) = session.writer.take() {
                writer.Finalize().map_err(|e| mf("chiusura", e))?;
            }
        }
        Ok(())
    }

    struct ReaderSession {
        reader: Option<IMFSourceReader>,
        shutdown: ShutdownFn,
        _readwrite: Library,
        _plat: Library,
    }

    impl Drop for ReaderSession {
        fn drop(&mut self) {
            self.reader = None;
            // SAFETY: un `MFShutdown` per ogni `MFStartup` riuscito.
            let _ = unsafe { (self.shutdown)() };
        }
    }

    fn open_reader(path: &Path) -> Result<(ReaderSession, u32, u32, u32, f64)> {
        let map_load = |_| Error::msg(ERROR_NO_DECODE_VIDEO);
        let plat = unsafe { load("mfplat.dll") }.map_err(map_load)?;
        let readwrite = unsafe { load("mfreadwrite.dll") }.map_err(map_load)?;
        let (shutdown, create_media_type, create_attributes, create_reader) = unsafe {
            let startup: StartupFn = *plat.get(b"MFStartup\0").map_err(map_load)?;
            let shutdown: ShutdownFn = *plat.get(b"MFShutdown\0").map_err(map_load)?;
            let create_media_type: CreateFn =
                *plat.get(b"MFCreateMediaType\0").map_err(map_load)?;
            let create_attributes: CreateAttributesFn =
                *plat.get(b"MFCreateAttributes\0").map_err(map_load)?;
            let create_reader: CreateReaderFn = *readwrite
                .get(b"MFCreateSourceReaderFromURL\0")
                .map_err(map_load)?;
            startup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .ok()
                .map_err(|e| Error::msg(format!("lettura video (avvio): {}", e.message())))?;
            (
                shutdown,
                create_media_type,
                create_attributes,
                create_reader,
            )
        };
        let mut session = ReaderSession {
            reader: None,
            shutdown,
            _readwrite: readwrite,
            _plat: plat,
        };
        let (width, height, fps, duration_secs) = unsafe {
            let mut raw_attr = std::ptr::null_mut();
            create_attributes(&mut raw_attr, 1)
                .ok()
                .map_err(|e| Error::msg(format!("lettura video (attributi): {}", e.message())))?;
            let attributes = IMFAttributes::from_raw(raw_attr);
            let _ = attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

            let url = HSTRING::from(path.as_os_str());
            let mut raw_reader = std::ptr::null_mut();
            create_reader(PCWSTR(url.as_ptr()), attributes.as_raw(), &mut raw_reader)
                .ok()
                .map_err(|e| {
                    Error::msg(format!(
                        "Impossibile aprire questo video con Media Foundation: {}",
                        e.message()
                    ))
                })?;
            let reader = IMFSourceReader::from_raw(raw_reader);

            let native = reader
                .GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0)
                .map_err(|e| Error::msg(format!("lettura video (traccia): {}", e.message())))?;
            let (width, height) = native
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map(unpack_u64)
                .unwrap_or((0, 0));
            let (fps_num, fps_den) = native
                .GetUINT64(&MF_MT_FRAME_RATE)
                .map(unpack_u64)
                .unwrap_or((24, 1));
            let fps = if fps_den > 0 && fps_num > 0 {
                ((f64::from(fps_num) / f64::from(fps_den)).round() as u32).clamp(1, 120)
            } else {
                24
            };
            let duration_secs = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .and_then(|v: PROPVARIANT| u64::try_from(&v).ok())
                .map_or(0.0, |hns| hns as f64 / 10_000_000.0);

            let mut raw_mt = std::ptr::null_mut();
            create_media_type(&mut raw_mt)
                .ok()
                .map_err(|e| Error::msg(format!("lettura video (formato): {}", e.message())))?;
            let out_mt = IMFMediaType::from_raw(raw_mt);
            out_mt
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| Error::msg(format!("lettura video: {}", e.message())))?;
            out_mt
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| Error::msg(format!("lettura video: {}", e.message())))?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &out_mt)
                .map_err(|e| {
                    Error::msg(format!(
                        "Questo formato video non è decodificabile su questo PC: {}",
                        e.message()
                    ))
                })?;
            session.reader = Some(reader);
            (width, height, fps, duration_secs)
        };
        Ok((session, width, height, fps, duration_secs))
    }

    pub fn probe_video(path: &Path) -> Result<VideoInfo> {
        let (_session, width, height, fps, duration_secs) = open_reader(path)?;
        let frame_count = ((duration_secs * f64::from(fps)).round() as u32).max(1);
        Ok(VideoInfo {
            width,
            height,
            fps,
            frame_count,
            duration_secs,
        })
    }

    pub fn decode_video(path: &Path, _bytes: &[u8]) -> Result<DecodedVideo> {
        let (session, mut width, mut height, fps, _) = open_reader(path)?;
        let reader = session.reader.as_ref().expect("appena aperto");
        let mut frames = Vec::new();
        unsafe {
            if let Ok(cur) =
                reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                && let Ok(size) = cur.GetUINT64(&MF_MT_FRAME_SIZE)
            {
                let (w, h) = unpack_u64(size);
                if w > 0 && h > 0 {
                    width = w;
                    height = h;
                }
            }
            let stride = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .ok()
                .and_then(|mt| mt.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok())
                .map(|s| (s as i32).unsigned_abs() as usize)
                .filter(|&s| s >= width as usize)
                .unwrap_or(width as usize);
            loop {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .map_err(|e| Error::msg(format!("lettura video: {}", e.message())))?;
                if let Some(sample) = sample {
                    let buffer = sample
                        .ConvertToContiguousBuffer()
                        .map_err(|e| Error::msg(format!("lettura video: {}", e.message())))?;
                    let mut ptr = std::ptr::null_mut();
                    let mut cur_len = 0u32;
                    buffer
                        .Lock(&mut ptr, None, Some(&mut cur_len))
                        .map_err(|e| Error::msg(format!("lettura video: {}", e.message())))?;
                    let slice = std::slice::from_raw_parts(ptr, cur_len as usize);
                    let frame = nv12_to_rgba(slice, width, height, stride);
                    let _ = buffer.Unlock();
                    frames.push(frame);
                }
                if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
            }
        }
        if frames.is_empty() {
            return Err(Error::msg("Il video non contiene fotogrammi leggibili."));
        }
        Ok(DecodedVideo {
            width: frames[0].width,
            height: frames[0].height,
            fps,
            frames,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    //! Codifica MP4/H.264 su Linux/Unix tramite `libopenh264` caricata con
    //! `libloading` + il nostro muxer MP4 ISO-BMFF: nessuna dipendenza
    //! obbligatoria di link né ffmpeg; se `libopenh264` manca, si ripiega su
    //! una sequenza di PNG.

    use std::ffi::{
        c_char, c_float, c_int, c_long, c_longlong, c_uchar, c_uint, c_ulonglong, c_void,
    };
    use std::path::Path;

    use libloading::Library;

    use super::{
        DecodedVideo, ERROR_NO_DECODE_VIDEO, EncodeError, H264Sample, NOTICE_NO_MP4_LINUX,
        i420_to_rgba, parse_mp4_video_track, rgba_to_i420, split_annex_b, target_bitrate,
        write_h264_mp4,
    };
    use crate::error::{Error, Result};
    use crate::picture::Rgba;

    const MAX_LAYER_NUM_OF_FRAME: usize = 128;
    const VIDEO_FORMAT_I420: c_int = 23;
    const VIDEO_FRAME_TYPE_IDR: c_int = 1;
    const VIDEO_FRAME_TYPE_I: c_int = 2;

    #[repr(C)]
    struct SEncParamBase {
        i_usage_type: c_int,
        i_pic_width: c_int,
        i_pic_height: c_int,
        i_target_bitrate: c_int,
        i_rc_mode: c_int,
        f_max_frame_rate: c_float,
    }

    #[repr(C)]
    struct SSourcePicture {
        i_color_format: c_int,
        i_stride: [c_int; 4],
        p_data: [*mut c_uchar; 4],
        i_pic_width: c_int,
        i_pic_height: c_int,
        ui_time_stamp: c_longlong,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SLayerBSInfo {
        ui_temporal_id: c_uchar,
        ui_spatial_id: c_uchar,
        ui_quality_id: c_uchar,
        e_frame_type: c_int,
        ui_layer_type: c_uchar,
        i_sub_seq_id: c_int,
        i_nal_count: c_int,
        p_nal_length_in_byte: *mut c_int,
        p_bs_buf: *mut c_uchar,
    }

    /// Layout di `SLayerBSInfo` da OpenH264 2.6 (`libopenh264.so.8`), che ha
    /// aggiunto 16 byte in coda (portando la dimensione da 40 a 56 byte).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SLayerBSInfo26 {
        base: SLayerBSInfo,
        _ext: [usize; 2],
    }

    #[repr(C)]
    struct SFrameBSInfo {
        i_layer_num: c_int,
        s_layer_info: [SLayerBSInfo; MAX_LAYER_NUM_OF_FRAME],
        e_frame_type: c_int,
        i_frame_size_in_bytes: c_int,
        ui_time_stamp: c_longlong,
    }

    #[repr(C)]
    struct SFrameBSInfo26 {
        i_layer_num: c_int,
        s_layer_info: [SLayerBSInfo26; MAX_LAYER_NUM_OF_FRAME],
        e_frame_type: c_int,
        i_frame_size_in_bytes: c_int,
        ui_time_stamp: c_longlong,
    }

    #[repr(C)]
    struct OpenH264Version {
        major: c_uint,
        minor: c_uint,
        revision: c_uint,
        reserved: c_uint,
    }

    type VersionFn = unsafe extern "C" fn() -> OpenH264Version;

    /// Layout della vtable C++ di `ISVCEncoder` (`wels/codec_api.h`).
    #[repr(C)]
    struct ISVCEncoderVtbl {
        initialize: unsafe extern "C" fn(*mut ISVCEncoder, *const SEncParamBase) -> c_int,
        _initialize_ext: *const c_void,
        _get_default_params: *const c_void,
        uninitialize: unsafe extern "C" fn(*mut ISVCEncoder) -> c_int,
        encode_frame:
            unsafe extern "C" fn(*mut ISVCEncoder, *const SSourcePicture, *mut c_void) -> c_int,
    }

    #[repr(C)]
    struct ISVCEncoder {
        vtbl: *const ISVCEncoderVtbl,
    }

    type CreateFn = unsafe extern "C" fn(*mut *mut ISVCEncoder) -> c_int;
    type DestroyFn = unsafe extern "C" fn(*mut ISVCEncoder);

    struct OpenH264 {
        enc: *mut ISVCEncoder,
        initialized: bool,
        destroy: DestroyFn,
        _lib: Library,
    }

    impl Drop for OpenH264 {
        fn drop(&mut self) {
            if !self.enc.is_null() {
                // SAFETY: `enc` è valido fino a `destroy`, chiamato una volta sola.
                unsafe {
                    if self.initialized {
                        let _ = ((*(*self.enc).vtbl).uninitialize)(self.enc);
                    }
                    (self.destroy)(self.enc);
                }
                self.enc = std::ptr::null_mut();
            }
        }
    }

    fn load_openh264() -> std::result::Result<Library, EncodeError> {
        let candidates = [
            "libopenh264.so.8",
            "libopenh264.so.7",
            "libopenh264.so.6",
            "libopenh264.so",
            "libopenh264.dylib",
        ];
        for name in candidates {
            // SAFETY: caricamento della libreria condivisa di sistema `libopenh264`.
            if let Ok(lib) = unsafe { Library::new(name) } {
                return Ok(lib);
            }
        }
        crate::log::warn("MP4: libopenh264 non trovata sul sistema");
        Err(EncodeError::Unavailable(NOTICE_NO_MP4_LINUX.to_string()))
    }

    pub fn encode_mp4(
        path: &Path,
        frames: &[Rgba],
        width: u32,
        height: u32,
        fps: u32,
    ) -> std::result::Result<(), EncodeError> {
        let lib = load_openh264()?;
        let missing = |e: libloading::Error| {
            crate::log::warn(format!("MP4: funzione libopenh264 mancante: {e}"));
            EncodeError::Unavailable(NOTICE_NO_MP4_LINUX.to_string())
        };
        // SAFETY: firme stabili di `wels/codec_api.h`.
        let (create, destroy, abi_26) = unsafe {
            let abi_26 = lib
                .get::<VersionFn>(b"WelsGetCodecVersion\0")
                .map(|f| {
                    let v = f();
                    (v.major, v.minor) >= (2, 6)
                })
                .unwrap_or(false);
            (
                *lib.get::<CreateFn>(b"WelsCreateSVCEncoder\0")
                    .map_err(missing)?,
                *lib.get::<DestroyFn>(b"WelsDestroySVCEncoder\0")
                    .map_err(missing)?,
                abi_26,
            )
        };
        let mut enc: *mut ISVCEncoder = std::ptr::null_mut();
        let rc = unsafe { create(&mut enc) };
        if rc != 0 || enc.is_null() {
            return Err(EncodeError::Other(Error::msg(format!(
                "codifica MP4: inizializzazione di libopenh264 non riuscita ({rc})."
            ))));
        }
        let mut handle = OpenH264 {
            enc,
            initialized: false,
            destroy,
            _lib: lib,
        };

        let param = SEncParamBase {
            i_usage_type: 0, // CAMERA_VIDEO_REAL_TIME
            i_pic_width: width as c_int,
            i_pic_height: height as c_int,
            i_target_bitrate: target_bitrate(width, height, fps) as c_int,
            i_rc_mode: 0, // RC_QUALITY_MODE
            f_max_frame_rate: fps as c_float,
        };
        // SAFETY: `enc` è stato appena creato da `WelsCreateSVCEncoder`.
        let init_rc = unsafe { ((*(*handle.enc).vtbl).initialize)(handle.enc, &param) };
        if init_rc != 0 {
            return Err(EncodeError::Other(Error::msg(format!(
                "codifica MP4: parametri non accettati da libopenh264 ({init_rc})."
            ))));
        }
        handle.initialized = true;

        let mut sps: Option<Vec<u8>> = None;
        let mut pps: Option<Vec<u8>> = None;
        let mut samples: Vec<H264Sample> = Vec::with_capacity(frames.len());
        let cw = (width / 2) as c_int;

        for (idx, frame) in frames.iter().enumerate() {
            let (mut y, mut u, mut v) = rgba_to_i420(frame, width, height);
            let pic = SSourcePicture {
                i_color_format: VIDEO_FORMAT_I420,
                i_stride: [width as c_int, cw, cw, 0],
                p_data: [
                    y.as_mut_ptr(),
                    u.as_mut_ptr(),
                    v.as_mut_ptr(),
                    std::ptr::null_mut(),
                ],
                i_pic_width: width as c_int,
                i_pic_height: height as c_int,
                ui_time_stamp: ((idx as i64) * 1000 / i64::from(fps)) as c_longlong,
            };
            // SAFETY: `SFrameBSInfo`/`SFrameBSInfo26` sono struct C azzerabili
            // riempite da `EncodeFrame` secondo l'ABI della libreria caricata.
            let mut info_26: SFrameBSInfo26 = unsafe { std::mem::zeroed() };
            let mut info_25: SFrameBSInfo = unsafe { std::mem::zeroed() };
            let rc = unsafe {
                let ptr = if abi_26 {
                    (&raw mut info_26).cast::<c_void>()
                } else {
                    (&raw mut info_25).cast::<c_void>()
                };
                ((*(*handle.enc).vtbl).encode_frame)(handle.enc, &pic, ptr)
            };
            if rc != 0 {
                return Err(EncodeError::Other(Error::msg(format!(
                    "codifica MP4: errore libopenh264 al fotogramma {} ({rc}).",
                    idx + 1
                ))));
            }
            let mut avcc_frame = Vec::new();
            let frame_type = if abi_26 {
                info_26.e_frame_type
            } else {
                info_25.e_frame_type
            };
            let mut is_key = matches!(frame_type, VIDEO_FRAME_TYPE_IDR | VIDEO_FRAME_TYPE_I);
            let layer_num = if abi_26 {
                info_26.i_layer_num
            } else {
                info_25.i_layer_num
            };
            let layers = (layer_num.max(0) as usize).min(MAX_LAYER_NUM_OF_FRAME);
            for l in 0..layers {
                let layer = if abi_26 {
                    info_26.s_layer_info[l].base
                } else {
                    info_25.s_layer_info[l]
                };
                if layer.p_bs_buf.is_null()
                    || layer.p_nal_length_in_byte.is_null()
                    || layer.i_nal_count <= 0
                {
                    continue;
                }
                let nal_count = layer.i_nal_count as usize;
                // SAFETY: `p_nal_length_in_byte` ha `i_nal_count` elementi e
                // `p_bs_buf` contiene la somma delle loro lunghezze.
                let lengths =
                    unsafe { std::slice::from_raw_parts(layer.p_nal_length_in_byte, nal_count) };
                let total: usize = lengths
                    .iter()
                    .filter(|&&l| l > 0)
                    .map(|&l| l as usize)
                    .sum();
                let buf = unsafe { std::slice::from_raw_parts(layer.p_bs_buf, total) };
                for nalu in split_annex_b(buf) {
                    if nalu.is_empty() {
                        continue;
                    }
                    let nal_type = nalu[0] & 0x1F;
                    match nal_type {
                        7 => {
                            if sps.is_none() {
                                sps = Some(nalu.to_vec());
                            }
                        }
                        8 => {
                            if pps.is_none() {
                                pps = Some(nalu.to_vec());
                            }
                        }
                        _ => {
                            if nal_type == 5 {
                                is_key = true;
                            }
                            avcc_frame.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
                            avcc_frame.extend_from_slice(nalu);
                        }
                    }
                }
            }
            if !avcc_frame.is_empty() {
                samples.push(H264Sample {
                    data: avcc_frame,
                    keyframe: is_key || samples.is_empty(),
                });
            }
        }
        drop(handle);

        let (Some(sps), Some(pps)) = (sps, pps) else {
            return Err(EncodeError::Other(Error::msg(
                "codifica MP4: libopenh264 non ha prodotto intestazioni H.264 (SPS/PPS).",
            )));
        };
        write_h264_mp4(path, width, height, fps, &sps, &pps, &samples)?;
        Ok(())
    }

    // ── Decodifica MP4/H.264 tramite `libopenh264` (`ISVCDecoder`) ──────

    const VIDEO_BITSTREAM_AVC: c_int = 1;
    const ERROR_CON_SLICE_COPY: c_int = 2;

    #[repr(C)]
    struct SVideoProperty {
        size: c_uint,
        e_video_bs_type: c_int,
    }

    #[repr(C)]
    struct SDecodingParam {
        p_file_name_restructed: *mut c_char,
        ui_cpu_load: c_uint,
        ui_target_dq_layer: c_uchar,
        e_ec_active_idc: c_int,
        b_parse_only: bool,
        s_video_property: SVideoProperty,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SSysMEMBuffer {
        i_width: c_int,
        i_height: c_int,
        i_format: c_int,
        i_stride: [c_int; 2],
    }

    #[repr(C)]
    struct SBufferInfo {
        i_buffer_status: c_int,
        ui_in_bs_time_stamp: c_ulonglong,
        ui_out_yuv_time_stamp: c_ulonglong,
        s_system_buffer: SSysMEMBuffer,
        p_dst: [*mut c_uchar; 3],
    }

    /// Layout della vtable C++ di `ISVCDecoder` (`wels/codec_api.h`).
    #[repr(C)]
    struct ISVCDecoderVtbl {
        initialize: unsafe extern "C" fn(*mut ISVCDecoder, *const SDecodingParam) -> c_long,
        uninitialize: unsafe extern "C" fn(*mut ISVCDecoder) -> c_long,
        _decode_frame: *const c_void,
        decode_frame_no_delay: unsafe extern "C" fn(
            *mut ISVCDecoder,
            *const c_uchar,
            c_int,
            *mut *mut c_uchar,
            *mut SBufferInfo,
        ) -> c_int,
        _decode_frame2: *const c_void,
        flush_frame:
            unsafe extern "C" fn(*mut ISVCDecoder, *mut *mut c_uchar, *mut SBufferInfo) -> c_int,
    }

    #[repr(C)]
    struct ISVCDecoder {
        vtbl: *const ISVCDecoderVtbl,
    }

    type CreateDecFn = unsafe extern "C" fn(*mut *mut ISVCDecoder) -> c_long;
    type DestroyDecFn = unsafe extern "C" fn(*mut ISVCDecoder);

    struct OpenH264Decoder {
        dec: *mut ISVCDecoder,
        initialized: bool,
        destroy: DestroyDecFn,
        _lib: Library,
    }

    impl Drop for OpenH264Decoder {
        fn drop(&mut self) {
            if !self.dec.is_null() {
                // SAFETY: `dec` è valido fino a `destroy`, chiamato una volta sola.
                unsafe {
                    if self.initialized {
                        let _ = ((*(*self.dec).vtbl).uninitialize)(self.dec);
                    }
                    (self.destroy)(self.dec);
                }
                self.dec = std::ptr::null_mut();
            }
        }
    }

    /// Converte un campione AVCC (prefissi lunghezza di `nal_len_size` byte) in
    /// flusso H.264 Annex-B con codici di avvio `00 00 00 01`.
    fn avcc_sample_to_annex_b(sample: &[u8], nal_len_size: usize, out: &mut Vec<u8>) {
        let mut pos = 0usize;
        while pos + nal_len_size <= sample.len() {
            let mut len = 0usize;
            for &b in &sample[pos..pos + nal_len_size] {
                len = (len << 8) | usize::from(b);
            }
            pos += nal_len_size;
            if len == 0 || pos + len > sample.len() {
                break;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&sample[pos..pos + len]);
            pos += len;
        }
    }

    fn copy_decoded_frame(dst: [*mut c_uchar; 3], info: &SBufferInfo) -> Option<Rgba> {
        if info.i_buffer_status != 1 {
            return None;
        }
        let sys = info.s_system_buffer;
        let width = u32::try_from(sys.i_width).ok()?;
        let height = u32::try_from(sys.i_height).ok()?;
        let y_stride = usize::try_from(sys.i_stride[0]).ok()?;
        let uv_stride = usize::try_from(sys.i_stride[1]).ok()?;
        if width == 0
            || height == 0
            || y_stride < width as usize
            || uv_stride < (width as usize) / 2
            || dst[0].is_null()
            || dst[1].is_null()
            || dst[2].is_null()
        {
            return None;
        }
        let uv_h = (height as usize).div_ceil(2);
        // SAFETY: `DecodeFrameNoDelay` / `FlushFrame` con `iBufferStatus == 1`
        // popola i 3 piani I420 validi fino alla prossima chiamata al decoder.
        let (y_plane, u_plane, v_plane) = unsafe {
            (
                std::slice::from_raw_parts(dst[0], y_stride * height as usize),
                std::slice::from_raw_parts(dst[1], uv_stride * uv_h),
                std::slice::from_raw_parts(dst[2], uv_stride * uv_h),
            )
        };
        Some(i420_to_rgba(
            y_plane, u_plane, v_plane, y_stride, uv_stride, width, height,
        ))
    }

    pub fn decode_video(_path: &Path, bytes: &[u8]) -> Result<DecodedVideo> {
        let track = parse_mp4_video_track(bytes).ok_or_else(|| {
            Error::msg(
                "Formato video non supportato: su Linux si possono modificare video MP4/MOV con codifica H.264, AVI MJPEG o cartelle di PNG.",
            )
        })?;
        if track.sps.is_empty() || track.pps.is_empty() || track.samples.is_empty() {
            return Err(Error::msg(
                "Questo MP4 non usa H.264 (avcC): convertilo in MP4 H.264 oppure usa una cartella di fotogrammi PNG.",
            ));
        }

        let lib = load_openh264().map_err(|_| Error::msg(ERROR_NO_DECODE_VIDEO))?;
        let missing = |_| Error::msg(ERROR_NO_DECODE_VIDEO);
        // SAFETY: firme stabili di `wels/codec_api.h`.
        let (create, destroy) = unsafe {
            (
                *lib.get::<CreateDecFn>(b"WelsCreateDecoder\0")
                    .map_err(missing)?,
                *lib.get::<DestroyDecFn>(b"WelsDestroyDecoder\0")
                    .map_err(missing)?,
            )
        };
        let mut dec: *mut ISVCDecoder = std::ptr::null_mut();
        let rc = unsafe { create(&mut dec) };
        if rc != 0 || dec.is_null() {
            return Err(Error::msg(format!(
                "decodifica MP4: inizializzazione di libopenh264 non riuscita ({rc})."
            )));
        }
        let mut handle = OpenH264Decoder {
            dec,
            initialized: false,
            destroy,
            _lib: lib,
        };

        let param = SDecodingParam {
            p_file_name_restructed: std::ptr::null_mut(),
            ui_cpu_load: 0,
            ui_target_dq_layer: u8::MAX,
            e_ec_active_idc: ERROR_CON_SLICE_COPY,
            b_parse_only: false,
            s_video_property: SVideoProperty {
                size: std::mem::size_of::<SVideoProperty>() as c_uint,
                e_video_bs_type: VIDEO_BITSTREAM_AVC,
            },
        };
        let init_rc = unsafe { ((*(*handle.dec).vtbl).initialize)(handle.dec, &param) };
        if init_rc != 0 {
            return Err(Error::msg(format!(
                "decodifica MP4: parametri non accettati da libopenh264 ({init_rc})."
            )));
        }
        handle.initialized = true;

        // Alimenta SPS/PPS all'inizio del flusso.
        let mut header_bs = Vec::new();
        for sps in &track.sps {
            header_bs.extend_from_slice(&[0, 0, 0, 1]);
            header_bs.extend_from_slice(sps);
        }
        for pps in &track.pps {
            header_bs.extend_from_slice(&[0, 0, 0, 1]);
            header_bs.extend_from_slice(pps);
        }

        let mut frames = Vec::with_capacity(track.samples.len());
        let mut annex_b = Vec::new();
        for (idx, &(off, len)) in track.samples.iter().enumerate() {
            let end = off.saturating_add(len);
            if end > bytes.len() || len == 0 {
                continue;
            }
            annex_b.clear();
            if idx == 0 {
                annex_b.extend_from_slice(&header_bs);
            }
            avcc_sample_to_annex_b(&bytes[off..end], track.nal_len_size, &mut annex_b);
            if annex_b.is_empty() {
                continue;
            }
            let mut dst: [*mut c_uchar; 3] = [std::ptr::null_mut(); 3];
            let mut info: SBufferInfo = unsafe { std::mem::zeroed() };
            let _ = unsafe {
                ((*(*handle.dec).vtbl).decode_frame_no_delay)(
                    handle.dec,
                    annex_b.as_ptr(),
                    annex_b.len() as c_int,
                    dst.as_mut_ptr(),
                    &mut info,
                )
            };
            if let Some(frame) = copy_decoded_frame(dst, &info) {
                frames.push(frame);
            }
        }
        // Svuota eventuali fotogrammi rimasti nel buffer interno del decoder.
        for _ in 0..32 {
            let mut dst: [*mut c_uchar; 3] = [std::ptr::null_mut(); 3];
            let mut info: SBufferInfo = unsafe { std::mem::zeroed() };
            let _ = unsafe {
                ((*(*handle.dec).vtbl).flush_frame)(handle.dec, dst.as_mut_ptr(), &mut info)
            };
            if let Some(frame) = copy_decoded_frame(dst, &info) {
                frames.push(frame);
            } else {
                break;
            }
        }
        drop(handle);

        if frames.is_empty() {
            return Err(Error::msg(
                "Non è stato possibile decodificare nessun fotogramma da questo video MP4.",
            ));
        }
        Ok(DecodedVideo {
            width: frames[0].width,
            height: frames[0].height,
            fps: track.fps,
            frames,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_frame(w: u32, h: u32, r: u8, g: u8, b: u8) -> Rgba {
        Rgba {
            width: w,
            height: h,
            pixels: [r, g, b, 255].repeat((w * h) as usize),
        }
    }

    fn build_fake_avi(chunks: &[&[u8]]) -> Vec<u8> {
        let mut movi = Vec::new();
        movi.extend_from_slice(b"movi");
        for chunk in chunks {
            movi.extend_from_slice(b"00dc");
            movi.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            movi.extend_from_slice(chunk);
            if chunk.len() & 1 == 1 {
                movi.push(0);
            }
        }
        let mut avi = Vec::new();
        avi.extend_from_slice(b"AVI ");
        avi.extend_from_slice(b"LIST");
        avi.extend_from_slice(&(movi.len() as u32).to_le_bytes());
        avi.extend_from_slice(&movi);

        let mut riff = Vec::new();
        riff.extend_from_slice(b"RIFF");
        riff.extend_from_slice(&(avi.len() as u32).to_le_bytes());
        riff.extend_from_slice(&avi);
        riff
    }

    #[test]
    fn legge_fotogrammi_da_avi() {
        let f1 = picture::encode_png(&solid_frame(16, 12, 200, 30, 40)).unwrap();
        let f2 = picture::encode_png(&solid_frame(16, 12, 20, 180, 90)).unwrap();
        let avi = build_fake_avi(&[&f1, &f2]);
        let decoded = read_avi_frames(&avi).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!((decoded[0].width, decoded[0].height), (16, 12));
        assert_eq!(&decoded[0].pixels[0..3], &[200, 30, 40]);
        assert_eq!(&decoded[1].pixels[0..3], &[20, 180, 90]);
        assert!(read_avi_frames(b"non avi").is_err());
    }

    #[test]
    fn muxer_mp4_e_lettura_dimensioni() {
        let dir = std::env::temp_dir().join(format!("video-mux-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.mp4.part");
        // Finti SPS/PPS e due campioni.
        let sps = [0x67, 0x42, 0xC0, 0x1E, 0xD9];
        let pps = [0x68, 0xCE, 0x38, 0x80];
        let samples = vec![
            H264Sample {
                data: vec![0, 0, 0, 2, 0x65, 0x88],
                keyframe: true,
            },
            H264Sample {
                data: vec![0, 0, 0, 2, 0x41, 0x9A],
                keyframe: false,
            },
        ];
        write_h264_mp4(&path, 832, 480, 16, &sps, &pps, &samples).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert_eq!(mp4_dimensions(&bytes), Some((832, 480)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_annex_b_separa_i_nal() {
        let data = [
            0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1E, 0, 0, 1, 0x68, 0xCE, 0, 0, 0, 1, 0x65, 0xAA, 0xBB,
        ];
        let nals = split_annex_b(&data);
        assert_eq!(nals.len(), 3);
        assert_eq!(nals[0], &[0x67, 0x42, 0xC0, 0x1E]);
        assert_eq!(nals[1], &[0x68, 0xCE]);
        assert_eq!(nals[2], &[0x65, 0xAA, 0xBB]);
    }

    #[test]
    fn codifica_mp4_o_segnala_mancanza_codificatore() {
        let dir = std::env::temp_dir().join(format!("video-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.mp4.part");
        let frames = vec![
            solid_frame(128, 96, 220, 40, 40),
            solid_frame(128, 96, 40, 200, 60),
            solid_frame(128, 96, 40, 80, 220),
            solid_frame(128, 96, 230, 220, 50),
        ];
        match encode_mp4(&path, &frames, 16) {
            Ok(()) => {
                let bytes = std::fs::read(&path).unwrap();
                assert_eq!(&bytes[4..8], b"ftyp");
                assert_eq!(mp4_dimensions(&bytes), Some((128, 96)));
                assert!(bytes.len() > 400, "MP4 troppo piccolo: {}", bytes.len());
            }
            Err(EncodeError::Unavailable(msg)) => {
                assert!(!msg.is_empty());
            }
            Err(EncodeError::Other(e)) => panic!("errore inatteso nella codifica MP4: {e}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conversione_nv12_ha_dimensione_esatta() {
        let frame = solid_frame(16, 12, 120, 180, 60);
        let nv12 = rgba_to_nv12(&frame, 16, 12);
        // Y: 16*12 = 192, UV interlacciato: 16*12/2 = 96.
        assert_eq!(nv12.len(), 16 * 12 * 3 / 2);
        let back = nv12_to_rgba(&nv12, 16, 12, 16);
        assert_eq!((back.width, back.height), (16, 12));
        assert!((i32::from(back.pixels[0]) - 120).abs() <= 4);
        assert!((i32::from(back.pixels[1]) - 180).abs() <= 4);
        assert!((i32::from(back.pixels[2]) - 60).abs() <= 4);
    }

    #[test]
    fn sequenza_png_di_riserva() {
        let dir = std::env::temp_dir().join(format!("video-seq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let frames = vec![
            solid_frame(16, 16, 10, 20, 30),
            solid_frame(16, 16, 40, 50, 60),
        ];
        save_png_sequence(&dir, &frames).unwrap();
        assert!(dir.join("frame-0001.png").is_file());
        assert!(dir.join("frame-0002.png").is_file());
        let info = probe_video(&dir).unwrap();
        assert_eq!((info.width, info.height, info.frame_count), (16, 16, 2));
        let decoded = read_video_frames(&dir).unwrap();
        assert_eq!(decoded.frames.len(), 2);
        assert_eq!(&decoded.frames[1].pixels[0..3], &[40, 50, 60]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn codifica_e_decodifica_mp4_roundtrip() {
        let dir = std::env::temp_dir().join(format!("video-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("roundtrip.mp4");
        let frames = vec![
            solid_frame(128, 96, 220, 40, 40),
            solid_frame(128, 96, 40, 200, 60),
            solid_frame(128, 96, 40, 80, 220),
            solid_frame(128, 96, 230, 220, 50),
            solid_frame(128, 96, 180, 60, 200),
        ];
        match encode_mp4(&path, &frames, 16) {
            Ok(()) => {
                let info = probe_video(&path).unwrap();
                assert_eq!(
                    (info.width, info.height, info.fps, info.frame_count),
                    (128, 96, 16, 5)
                );
                let decoded = read_video_frames(&path).unwrap();
                assert_eq!((decoded.width, decoded.height, decoded.fps), (128, 96, 16));
                assert_eq!(decoded.frames.len(), 5);
                // Verifica che il colore del primo fotogramma (rosso) sopravviva alla compressione H.264.
                let px = &decoded.frames[0].pixels;
                let center = ((48 * 128 + 64) * 4) as usize;
                assert!(
                    px[center] > 180 && px[center + 1] < 90 && px[center + 2] < 90,
                    "decoded[0] rgb={:?}",
                    &px[center..center + 4]
                );
            }
            Err(EncodeError::Unavailable(_)) => {}
            Err(EncodeError::Other(e)) => panic!("errore inatteso: {e}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taglio_a_pezzi_sovrapposti_e_fusione() {
        // Video breve: un solo pezzo.
        let one = plan_video_chunks(33, 49, 5, 4);
        assert_eq!(
            one,
            vec![VideoChunk {
                start: 0,
                end: 33,
                overlap_prev: 0
            }]
        );

        // Video lungo (120 fotogrammi con tetto 49 e sovrapposizione 5): più pezzi tutti di forma 4n+1.
        let many = plan_video_chunks(120, 49, 5, 4);
        assert!(many.len() >= 3);
        assert_eq!(many.first().unwrap().start, 0);
        assert_eq!(many.last().unwrap().end, 120);
        for (i, c) in many.iter().enumerate() {
            let len = c.end - c.start;
            assert!(
                (5..=49).contains(&len) && (len - 1).is_multiple_of(4),
                "len={len}"
            );
            if i > 0 {
                assert!(c.overlap_prev >= 5);
                assert_eq!(many[i - 1].end - c.start, c.overlap_prev);
            }
        }

        // Fusione: il risultato ha esattamente il numero totale di fotogrammi e fonde la sovrapposizione.
        let a = vec![solid_frame(4, 4, 0, 0, 0); 9];
        let b = vec![solid_frame(4, 4, 200, 100, 50); 9];
        let stitched = stitch_chunks(&[a, b], &[0, 3]);
        assert_eq!(stitched.len(), 15);
        assert_eq!(&stitched[0].pixels[0..3], &[0, 0, 0]);
        assert_eq!(&stitched[14].pixels[0..3], &[200, 100, 50]);
        // Fotogramma centrale della sovrapposizione: circa a metà (t = 0.5).
        assert!((i32::from(stitched[7].pixels[0]) - 100).abs() <= 2);
    }

    #[test]
    fn durata_massima_cresce_con_la_vram() {
        let model = diffusion::catalog_model("wan22-ti2v-5b-q4_k_m")
            .unwrap()
            .spec();
        let small_gpu = max_frames_for_memory(&model, 832, 480, Some(8 * 1024 * 1024 * 1024), true);
        let big_gpu = max_frames_for_memory(&model, 832, 480, Some(24 * 1024 * 1024 * 1024), false);
        assert!(small_gpu >= 5 && (small_gpu - 1).is_multiple_of(4));
        assert!(big_gpu >= small_gpu && (big_gpu - 1).is_multiple_of(4));
    }
}
