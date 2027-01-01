//! Le operazioni sulle immagini che servono a "Modifica" (ADR 0040, fase 2):
//! leggere PNG e JPEG, cambiare misura, allargare la tela, preparare le
//! maschere e rimettere la parte creata nell'immagine originale.
//!
//! Tutto in memoria, a 8 bit per canale RGBA, senza librerie grafiche: le
//! immagini da modificare sono poche e una alla volta.

use crate::error::{Error, Result};

/// Il lato più lungo che si accetta (lo stesso tetto di `sd-server` è 4096
/// per creare, ma le foto da modificare possono essere più grandi).
const MAX_SIDE: u32 = 16_384;

/// Un'immagine RGBA a 8 bit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` byte, riga dopo riga.
    pub pixels: Vec<u8>,
}

impl Rgba {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    fn at(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }
}

fn unreadable(e: impl std::fmt::Display) -> Error {
    Error::msg(format!("immagine non leggibile: {e}"))
}

pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

pub fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// Larghezza e altezza, leggendo solo l'intestazione.
pub fn size_of(bytes: &[u8]) -> Result<(u32, u32)> {
    if is_png(bytes) {
        return crate::diffusion::png_size(bytes).ok_or_else(|| unreadable("PNG"));
    }
    if is_jpeg(bytes) {
        let mut decoder =
            zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes));
        decoder.decode_headers().map_err(unreadable)?;
        let (w, h) = decoder.dimensions().ok_or_else(|| unreadable("JPEG"))?;
        return Ok((w as u32, h as u32));
    }
    Err(Error::msg("L'immagine deve essere un PNG o un JPEG."))
}

/// Legge un PNG o un JPEG in RGBA.
pub fn decode(bytes: &[u8]) -> Result<Rgba> {
    let (width, height) = size_of(bytes)?;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::msg(format!(
            "L'immagine è troppo grande: al massimo {MAX_SIDE} pixel per lato."
        )));
    }
    if is_png(bytes) {
        decode_png(bytes)
    } else {
        decode_jpeg(bytes)
    }
}

fn decode_png(bytes: &[u8]) -> Result<Rgba> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().map_err(unreadable)?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(unreadable("dimensioni non valide o superiori al limite"));
    }
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| unreadable("troppo grande"))?
    ];
    let info = reader.next_frame(&mut buffer).map_err(unreadable)?;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(unreadable("colori indicizzati")),
    };
    let mut out = Rgba::new(info.width, info.height);
    for (i, px) in buffer[..info.buffer_size()]
        .chunks_exact(channels)
        .enumerate()
    {
        let rgba = match channels {
            1 => [px[0], px[0], px[0], 255],
            2 => [px[0], px[0], px[0], px[1]],
            3 => [px[0], px[1], px[2], 255],
            _ => [px[0], px[1], px[2], px[3]],
        };
        out.pixels[i * 4..i * 4 + 4].copy_from_slice(&rgba);
    }
    Ok(out)
}

fn decode_jpeg(bytes: &[u8]) -> Result<Rgba> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(MAX_SIDE as usize)
        .set_max_height(MAX_SIDE as usize);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_jpeg::zune_core::bytestream::ZCursor::new(bytes),
        options,
    );
    let pixels = decoder.decode().map_err(unreadable)?;
    let (w, h) = decoder.dimensions().ok_or_else(|| unreadable("JPEG"))?;
    if pixels.len() != w * h * 4 {
        return Err(unreadable("JPEG con canali inattesi"));
    }
    Ok(Rgba {
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

/// Scrive un PNG RGBA (o RGB, se nessun pixel è trasparente).
pub fn encode_png(image: &Rgba) -> Result<Vec<u8>> {
    let opaque = image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer;
        if opaque {
            encoder.set_color(png::ColorType::Rgb);
            writer = encoder.write_header().map_err(unreadable)?;
            let rgb: Vec<u8> = image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            writer.write_image_data(&rgb).map_err(unreadable)?;
        } else {
            encoder.set_color(png::ColorType::Rgba);
            writer = encoder.write_header().map_err(unreadable)?;
            writer.write_image_data(&image.pixels).map_err(unreadable)?;
        }
    }
    Ok(out)
}

/// Scrive una maschera (un canale) come PNG in scala di grigi.
pub fn encode_mask(mask: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(unreadable)?;
        writer.write_image_data(mask).map_err(unreadable)?;
    }
    Ok(out)
}

/// Scrive una maschera come PNG RGBA con trasparenza per l'API di OpenAI:
/// i pixel da rifare (`>= 128`) diventano trasparenti (`alpha = 0`), quelli
/// da tenere restano opachi (`alpha = 255`).
pub fn encode_alpha_mask(mask: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut rgba = Rgba::new(width, height);
    let max_pixels = (width as usize).saturating_mul(height as usize);
    for (i, &v) in mask.iter().take(max_pixels).enumerate() {
        let alpha = if v >= 128 { 0 } else { 255 };
        rgba.pixels[i * 4..i * 4 + 4].copy_from_slice(&[0, 0, 0, alpha]);
    }
    encode_png(&rgba)
}

/// I pesi di un ricampionamento lineare su un asse: per ogni pixel di
/// uscita, il primo pixel di entrata e i pesi. Allargando è un'interpolazione
/// bilineare; rimpicciolendo, una media sull'area coperta (niente scalette).
fn axis_weights(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let from = from.max(1);
    let to = to.max(1);
    let scale = f64::from(from) / f64::from(to);
    let support = scale.max(1.0);
    (0..to)
        .map(|x| {
            let center = (f64::from(x) + 0.5) * scale - 0.5;
            let start = (center - support).floor().max(0.0) as usize;
            let end = ((center + support).ceil() as usize).min(from as usize - 1);
            let mut weights: Vec<f32> = (start..=end)
                .map(|i| (1.0 - ((i as f64 - center).abs() / support)).max(0.0) as f32)
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                weights.iter_mut().for_each(|w| *w /= sum);
            } else {
                // Fuori dai bordi: il pixel più vicino.
                weights = vec![0.0; end - start + 1];
                let nearest = center.round().clamp(start as f64, end as f64) as usize;
                weights[nearest - start] = 1.0;
            }
            (start, weights)
        })
        .collect()
}

/// Cambia la misura di un'immagine con `channels` canali per pixel.
fn resample(pixels: &[u8], channels: usize, w: u32, h: u32, to_w: u32, to_h: u32) -> Vec<u8> {
    let (to_w, to_h) = (to_w.max(1), to_h.max(1));
    if (w, h) == (to_w, to_h) {
        return pixels.to_vec();
    }
    // Prima in orizzontale (in f32), poi in verticale.
    let xs = axis_weights(w, to_w);
    let mut row_pass = vec![0f32; to_w as usize * h as usize * channels];
    for y in 0..h as usize {
        let line = &pixels[y * w as usize * channels..(y + 1) * w as usize * channels];
        for (x, (start, weights)) in xs.iter().enumerate() {
            let out = &mut row_pass[(y * to_w as usize + x) * channels..][..channels];
            for (k, weight) in weights.iter().enumerate() {
                let px = &line[(start + k) * channels..][..channels];
                for c in 0..channels {
                    out[c] += f32::from(px[c]) * weight;
                }
            }
        }
    }
    let ys = axis_weights(h, to_h);
    let mut out = vec![0u8; to_w as usize * to_h as usize * channels];
    let stride = to_w as usize * channels;
    for (y, (start, weights)) in ys.iter().enumerate() {
        let target = &mut out[y * stride..(y + 1) * stride];
        let mut acc = vec![0f32; stride];
        for (k, weight) in weights.iter().enumerate() {
            let line = &row_pass[(start + k) * stride..(start + k + 1) * stride];
            for (a, v) in acc.iter_mut().zip(line) {
                *a += v * weight;
            }
        }
        for (t, a) in target.iter_mut().zip(acc) {
            *t = a.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub fn resize(image: &Rgba, width: u32, height: u32) -> Rgba {
    Rgba {
        width: width.max(1),
        height: height.max(1),
        pixels: resample(&image.pixels, 4, image.width, image.height, width, height),
    }
}

pub fn resize_mask(mask: &[u8], w: u32, h: u32, to_w: u32, to_h: u32) -> Vec<u8> {
    resample(mask, 1, w, h, to_w, to_h)
}

/// La maschera di un PNG dipinto nella pagina: bianco (o opaco) = da
/// rifare. Si guarda il canale più chiaro, pesato con la trasparenza.
pub fn mask_from_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    if !is_png(bytes) {
        return Err(Error::msg("La maschera deve essere un PNG."));
    }
    let image = decode_png(bytes)?;
    let mask = image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let light = u16::from(p[0].max(p[1]).max(p[2]));
            (light * u16::from(p[3]) / 255) as u8
        })
        .collect();
    Ok((mask, image.width, image.height))
}

/// La maschera nel formato dell'API di OpenAI (`POST /v1/images/edits`):
/// i pixel trasparenti (`alpha < 255`) indicano la zona da rifare. Se il PNG
/// è tutto opaco (maschera in scala di grigi) vale la convenzione bianco = da
/// rifare come in [`mask_from_png`].
pub fn mask_from_openai_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    if !is_png(bytes) {
        return Err(Error::msg("La maschera deve essere un PNG."));
    }
    let image = decode_png(bytes)?;
    let pixels = image.pixels.as_chunks::<4>().0;
    let has_transparency = pixels.iter().any(|p| p[3] < 255);
    let mask = if has_transparency {
        pixels.iter().map(|p| 255 - p[3]).collect()
    } else {
        pixels.iter().map(|p| p[0].max(p[1]).max(p[2])).collect()
    };
    Ok((mask, image.width, image.height))
}

/// Allarga la tela: i pixel nuovi ripetono quelli del bordo, così il modello
/// parte da colori che c'entrano. Restituisce anche la maschera (255 = parte
/// nuova da creare).
pub fn pad(image: &Rgba, left: u32, top: u32, right: u32, bottom: u32) -> (Rgba, Vec<u8>) {
    if image.width == 0 || image.height == 0 {
        return (Rgba::new(1, 1), vec![255u8; 1]);
    }
    let width = image
        .width
        .saturating_add(left)
        .saturating_add(right)
        .min(MAX_SIDE);
    let height = image
        .height
        .saturating_add(top)
        .saturating_add(bottom)
        .min(MAX_SIDE);
    let mut out = Rgba::new(width, height);
    let mut mask = vec![255u8; width as usize * height as usize];
    for y in 0..height {
        let sy = y.saturating_sub(top).min(image.height - 1);
        for x in 0..width {
            let sx = x.saturating_sub(left).min(image.width - 1);
            let from = image.at(sx, sy);
            let to = out.at(x, y);
            out.pixels[to..to + 4].copy_from_slice(&image.pixels[from..from + 4]);
            let inside = x >= left
                && x < left.saturating_add(image.width)
                && y >= top
                && y < top.saturating_add(image.height);
            if inside {
                mask[y as usize * width as usize + x as usize] = 0;
            }
        }
    }
    (out, mask)
}

/// Allarga la maschera di `radius` pixel e ne sfuma il bordo: la parte
/// creata si fonde con quella vecchia invece di avere uno stacco netto.
/// La maschera si legge come piena (≥ 128) o vuota; il risultato va da 255
/// (zona allargata) a 0 a `2 * radius` pixel da lì. Tempo lineare nei pixel,
/// qualunque sia il raggio.
pub fn feather(mask: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let on: Vec<u64> = mask.iter().map(|&v| u64::from(v >= 128) * 255).collect();
    if radius == 0 {
        return on.iter().map(|&v| v as u8).collect();
    }
    let (w, h, r) = (width as usize, height as usize, radius as usize);
    // Allargare = c'è almeno un pixel pieno nella finestra.
    let near = box_sum(&box_sum(&on, w, h, r, true), w, h, r, false);
    let grown: Vec<u64> = near.iter().map(|&c| if c > 0 { 255 } else { 0 }).collect();
    // Sfumare = la media nella finestra (ai bordi, solo la parte dentro).
    let sums = box_sum(&box_sum(&grown, w, h, r, true), w, h, r, false);
    let span = |i: usize, len: usize| i.saturating_add(r).min(len - 1) - i.saturating_sub(r) + 1;
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let rows = span(y, h);
        for x in 0..w {
            let area = (rows * span(x, w)) as u64;
            out[y * w + x] = (sums[y * w + x] / area.max(1)) as u8;
        }
    }
    out
}

/// La somma nella finestra di `r` pixel per parte, lungo le righe
/// (`horizontal`) o le colonne, con una somma scorrevole in `u64` (nessun overflow).
fn box_sum(src: &[u64], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<u64> {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| {
        if horizontal {
            line * w + i
        } else {
            i * w + line
        }
    };
    let mut out = vec![0u64; src.len()];
    let mut prefix = vec![0u64; len + 1];
    for line in 0..lines {
        for i in 0..len {
            prefix[i + 1] = prefix[i] + src[at(line, i)];
        }
        for i in 0..len {
            let lo = i.saturating_sub(r);
            let hi = i.saturating_add(r).min(len - 1);
            out[at(line, i)] = prefix[hi + 1] - prefix[lo];
        }
    }
    out
}

// Rimette la parte creata nell'originale: dove la maschera è 255 vale la
/// nuova, dove è 0 resta la vecchia, in mezzo si mescolano. Le tre cose
/// hanno la stessa misura.
pub fn blend(original: &Rgba, generated: &Rgba, mask: &[u8]) -> Result<Rgba> {
    let size = (original.width, original.height);
    if (generated.width, generated.height) != size
        || mask.len() != original.width as usize * original.height as usize
    {
        return Err(Error::msg("misure diverse tra immagine e maschera"));
    }
    let mut out = original.clone();
    for (i, &m) in mask.iter().enumerate() {
        let m = u16::from(m);
        for c in 0..4 {
            let a = u16::from(original.pixels[i * 4 + c]);
            let b = u16::from(generated.pixels[i * 4 + c]);
            out.pixels[i * 4 + c] = ((a * (255 - m) + b * m + 127) / 255) as u8;
        }
    }
    Ok(out)
}

/// La misura in cui un modello lavora su un'immagine `w`×`h`: stesse
/// proporzioni, al massimo `max_pixels` (l'area per cui è fatto) e mai più
/// grande dell'originale, con i lati multipli di `multiple`.
pub fn working_size(w: u32, h: u32, max_pixels: f64, multiple: u32) -> (u32, u32) {
    let area = f64::from(w) * f64::from(h);
    let scale = (max_pixels / area).sqrt().min(1.0);
    let side = |v: u32| {
        let scaled = (f64::from(v) * scale).round() as u32;
        crate::diffusion::align(scaled, multiple).clamp(64, 4096)
    };
    (side(w), side(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Rgba {
        Rgba {
            width: w,
            height: h,
            pixels: rgba.repeat((w * h) as usize),
        }
    }

    #[test]
    fn png_andata_e_ritorno() {
        let mut image = solid(5, 3, [10, 20, 30, 255]);
        image.pixels[4..8].copy_from_slice(&[200, 100, 50, 255]);
        let png_bytes = encode_png(&image).unwrap();
        assert_eq!(size_of(&png_bytes).unwrap(), (5, 3));
        assert_eq!(decode(&png_bytes).unwrap(), image);
        // Con la trasparenza resta RGBA.
        let mut alpha = image.clone();
        alpha.pixels[3] = 0;
        assert_eq!(decode(&encode_png(&alpha).unwrap()).unwrap(), alpha);
        assert!(decode(b"non un'immagine").is_err());
    }

    #[test]
    fn jpeg_si_legge() {
        // Un JPEG 16×8 grigio, scritto da un programma qualunque.
        let jpeg = include_bytes!("../tests/data/grigio-16x8.jpg");
        assert_eq!(size_of(jpeg).unwrap(), (16, 8));
        let image = decode(jpeg).unwrap();
        assert_eq!((image.width, image.height), (16, 8));
        let p = &image.pixels[..4];
        assert!(p[0].abs_diff(128) < 8 && p[3] == 255, "{p:?}");
    }

    #[test]
    fn misure_e_colori_tenuti() {
        let image = solid(8, 4, [40, 80, 120, 255]);
        let big = resize(&image, 32, 16);
        assert_eq!((big.width, big.height), (32, 16));
        assert!(
            big.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [40, 80, 120, 255])
        );
        let small = resize(&big, 3, 2);
        assert!(
            small
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [40, 80, 120, 255])
        );
        assert_eq!(working_size(4000, 3000, 1_048_576.0, 16), (1184, 880));
        // Mai più grande dell'originale.
        assert_eq!(working_size(640, 480, 1_048_576.0, 64), (640, 512));
    }

    #[test]
    fn tela_allargata_e_maschera() {
        let mut image = solid(2, 2, [1, 2, 3, 255]);
        image.pixels[0..4].copy_from_slice(&[9, 9, 9, 255]);
        let (padded, mask) = pad(&image, 1, 0, 2, 1);
        assert_eq!((padded.width, padded.height), (5, 3));
        // L'angolo nuovo ripete il pixel del bordo vicino.
        assert_eq!(&padded.pixels[0..4], &[9, 9, 9, 255]);
        assert_eq!(
            mask,
            vec![
                255, 0, 0, 255, 255, 255, 0, 0, 255, 255, 255, 255, 255, 255, 255
            ]
        );
        let soft = feather(&mask, 5, 3, 1);
        assert!(soft.iter().all(|&v| v > 0));
    }

    #[test]
    fn la_fusione_segue_la_maschera() {
        let old = solid(2, 1, [0, 0, 0, 255]);
        let new = solid(2, 1, [255, 255, 255, 255]);
        let out = blend(&old, &new, &[0, 255]).unwrap();
        assert_eq!(out.pixels, vec![0, 0, 0, 255, 255, 255, 255, 255]);
        assert!(blend(&old, &new, &[0]).is_err());
        // La maschera dipinta: bianco opaco = da rifare, trasparente = no.
        let painted = Rgba {
            width: 2,
            height: 1,
            pixels: vec![255, 255, 255, 255, 255, 255, 255, 0],
        };
        let (mask, w, h) = mask_from_png(&encode_png(&painted).unwrap()).unwrap();
        assert_eq!((mask, w, h), (vec![255, 0], 2, 1));
        assert_eq!(
            encode_mask(&[0, 255], 2, 1)
                .map(|p| size_of(&p).unwrap())
                .unwrap(),
            (2, 1)
        );
    }

    #[test]
    fn maschera_openai_trasparente_e_opaca() {
        // Convenzione OpenAI: pixel trasparente = da rifare (255), opaco = da tenere (0).
        let alpha_png = encode_alpha_mask(&[255, 0], 2, 1).unwrap();
        let (mask, w, h) = mask_from_openai_png(&alpha_png).unwrap();
        assert_eq!((mask, w, h), (vec![255, 0], 2, 1));
        // Maschera tutta opaca (bianco = da rifare, nero = da tenere).
        let bw = Rgba {
            width: 2,
            height: 1,
            pixels: vec![0, 0, 0, 255, 255, 255, 255, 255],
        };
        let (mask_bw, w, h) = mask_from_openai_png(&encode_png(&bw).unwrap()).unwrap();
        assert_eq!((mask_bw, w, h), (vec![0, 255], 2, 1));
    }
}
