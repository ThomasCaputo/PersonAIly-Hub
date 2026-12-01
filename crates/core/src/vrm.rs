//! Lettura dei modelli VRM del companion (ADR 0033, fase 5).
//!
//! Un `.vrm` è un glTF binario (GLB) con l'estensione `VRMC_vrm` (VRM 1.0) o
//! `VRM` (VRM 0.x). Qui si legge solo quello che serve all'app senza
//! disegnare niente: l'intestazione, il JSON, le condizioni d'uso scritte
//! dall'autore, i nomi delle espressioni e la miniatura. Il modello lo
//! disegna la finestra del companion con three-vrm.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};

/// Un VRM più grande di così non si importa.
pub const MAX_VRM_BYTES: u64 = 250 * 1024 * 1024;
/// Il JSON di un VRM normale è di qualche centinaio di kB.
const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;
const MAX_THUMBNAIL_BYTES: u64 = 8 * 1024 * 1024;

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

const NOT_VRM: &str = "Il file non è un modello VRM.";

/// Una condizione d'uso scritta nel modello: la chiave del formato VRM e il
/// suo valore, come sono nel file (l'interfaccia li traduce se li conosce).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VrmTerm {
    pub key: String,
    pub value: String,
}

/// Quello che l'app sa di un VRM.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrmInfo {
    /// "1.0" oppure "0.x".
    pub version: String,
    pub title: String,
    pub authors: Vec<String>,
    /// Le condizioni d'uso dell'autore, nell'ordine del formato.
    pub terms: Vec<VrmTerm>,
    /// I nomi delle espressioni, come li usa three-vrm (quelli di VRM 0.x
    /// tradotti nei nomi di VRM 1.0: `joy` → `happy`).
    pub expressions: Vec<String>,
    #[serde(skip)]
    thumbnail: Option<Thumbnail>,
}

#[derive(Debug, Clone)]
struct Thumbnail {
    mime: &'static str,
    /// Dall'inizio del file.
    offset: u64,
    length: u64,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Legge l'intestazione e il JSON di un VRM.
pub fn inspect(path: &Path) -> Result<VrmInfo> {
    let mut file = std::fs::File::open(path)
        .map_err(|_| Error::msg("Non riesco ad aprire il modello VRM."))?;
    let size = file.metadata()?.len();
    if size > MAX_VRM_BYTES {
        return Err(Error::msg(
            "Il modello VRM è troppo grande (al massimo 250 MB).",
        ));
    }
    let mut header = [0u8; 20];
    file.read_exact(&mut header)
        .map_err(|_| Error::msg(NOT_VRM))?;
    if u32_at(&header, 0) != GLB_MAGIC || u32_at(&header, 4) != 2 {
        return Err(Error::msg(NOT_VRM));
    }
    let json_length = u32_at(&header, 12) as u64;
    if u32_at(&header, 16) != CHUNK_JSON || json_length > MAX_JSON_BYTES || 20 + json_length > size
    {
        return Err(Error::msg(NOT_VRM));
    }
    let mut json = vec![0u8; json_length as usize];
    file.read_exact(&mut json)
        .map_err(|_| Error::msg(NOT_VRM))?;
    let gltf: Value = serde_json::from_slice(&json).map_err(|_| Error::msg(NOT_VRM))?;

    // Il pezzo binario, se c'è, segue il JSON.
    let bin_header_at = 20 + json_length;
    let mut bin: Option<(u64, u64)> = None;
    if bin_header_at + 8 <= size {
        let mut chunk = [0u8; 8];
        file.seek(SeekFrom::Start(bin_header_at))?;
        if file.read_exact(&mut chunk).is_ok() && u32_at(&chunk, 4) == CHUNK_BIN {
            let start = bin_header_at + 8;
            let length = (u32_at(&chunk, 0) as u64).min(size.saturating_sub(start));
            bin = Some((start, length));
        }
    }
    parse(&gltf, bin)
}

fn text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(|s| s.trim().chars().take(500).collect())
        .unwrap_or_default()
}

fn index(value: Option<&Value>) -> Option<usize> {
    value.and_then(Value::as_u64).map(|n| n as usize)
}

/// Aggiunge una condizione se nel file c'è (testo, sì/no o numero).
fn term(terms: &mut Vec<VrmTerm>, meta: &Value, key: &str) {
    let value = match meta.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().chars().take(500).collect(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(items)) => {
            let joined: Vec<String> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            if joined.is_empty() {
                return;
            }
            joined.join(", ").chars().take(500).collect()
        }
        _ => return,
    };
    terms.push(VrmTerm {
        key: key.into(),
        value,
    });
}

/// Il nome che three-vrm dà a un'espressione predefinita di VRM 0.x.
fn v0_expression(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "neutral" => "neutral",
        "a" => "aa",
        "i" => "ih",
        "u" => "ou",
        "e" => "ee",
        "o" => "oh",
        "blink" => "blink",
        "blink_l" => "blinkLeft",
        "blink_r" => "blinkRight",
        "joy" => "happy",
        "angry" => "angry",
        "sorrow" => "sad",
        "fun" => "relaxed",
        "lookup" => "lookUp",
        "lookdown" => "lookDown",
        "lookleft" => "lookLeft",
        "lookright" => "lookRight",
        _ => return None,
    })
}

fn parse(gltf: &Value, bin: Option<(u64, u64)>) -> Result<VrmInfo> {
    let extensions = gltf.get("extensions");
    let mut expressions: Vec<String> = Vec::new();
    let mut terms = Vec::new();
    let (version, title, authors, image) = if let Some(vrm) =
        extensions.and_then(|e| e.get("VRMC_vrm"))
    {
        let meta = vrm.get("meta").unwrap_or(&Value::Null);
        for key in [
            "licenseUrl",
            "avatarPermission",
            "commercialUsage",
            "allowExcessivelyViolentUsage",
            "allowExcessivelySexualUsage",
            "allowPoliticalOrReligiousUsage",
            "allowAntisocialOrHateUsage",
            "creditNotation",
            "allowRedistribution",
            "modification",
            "otherLicenseUrl",
            "copyrightInformation",
            "thirdPartyLicenses",
        ] {
            term(&mut terms, meta, key);
        }
        if let Some(groups) = vrm.get("expressions") {
            for kind in ["preset", "custom"] {
                if let Some(map) = groups.get(kind).and_then(Value::as_object) {
                    expressions.extend(map.keys().cloned());
                }
            }
        }
        let authors = meta
            .get("authors")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().chars().take(100).collect::<String>())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        (
            "1.0",
            text(meta.get("name")),
            authors,
            index(meta.get("thumbnailImage")),
        )
    } else if let Some(vrm) = extensions.and_then(|e| e.get("VRM")) {
        let meta = vrm.get("meta").unwrap_or(&Value::Null);
        for key in [
            "allowedUserName",
            "violentUssageName",
            "sexualUssageName",
            "commercialUssageName",
            "licenseName",
            "otherPermissionUrl",
            "otherLicenseUrl",
        ] {
            term(&mut terms, meta, key);
        }
        if let Some(groups) = vrm
            .get("blendShapeMaster")
            .and_then(|b| b.get("blendShapeGroups"))
            .and_then(Value::as_array)
        {
            for group in groups {
                let preset = text(group.get("presetName")).to_lowercase();
                let name = match v0_expression(&preset) {
                    Some(known) => known.to_string(),
                    None => text(group.get("name")),
                };
                if !name.is_empty() {
                    expressions.push(name);
                }
            }
        }
        let author = text(meta.get("author"));
        // La miniatura di VRM 0.x è una texture, che punta a un'immagine.
        let image = index(meta.get("texture")).and_then(|t| {
            index(
                gltf.get("textures")
                    .and_then(|ts| ts.get(t))
                    .and_then(|t| t.get("source")),
            )
        });
        (
            "0.x",
            text(meta.get("title")),
            if author.is_empty() {
                vec![]
            } else {
                vec![author]
            },
            image,
        )
    } else {
        return Err(Error::msg(
            "Il file è un modello 3D ma non un VRM: servono le informazioni del personaggio (per esempio un file esportato da VRoid Studio).",
        ));
    };
    expressions.sort();
    expressions.dedup();
    expressions.truncate(200);
    let thumbnail = image.and_then(|i| thumbnail(gltf, i, bin));
    Ok(VrmInfo {
        version: version.into(),
        title,
        authors,
        terms,
        expressions,
        thumbnail,
    })
}

/// Dove sta nel file l'immagine `image`, se è dentro il pezzo binario.
fn thumbnail(gltf: &Value, image: usize, bin: Option<(u64, u64)>) -> Option<Thumbnail> {
    let (bin_start, bin_length) = bin?;
    let image = gltf.get("images")?.get(image)?;
    let mime = match image.get("mimeType")?.as_str()? {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        "image/webp" => "image/webp",
        _ => return None,
    };
    let view = gltf
        .get("bufferViews")?
        .get(index(image.get("bufferView"))?)?;
    if index(view.get("buffer"))? != 0 {
        return None;
    }
    let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0);
    let length = view.get("byteLength")?.as_u64()?;
    if length == 0 || length > MAX_THUMBNAIL_BYTES || offset.checked_add(length)? > bin_length {
        return None;
    }
    Some(Thumbnail {
        mime,
        offset: bin_start + offset,
        length,
    })
}

/// La miniatura scritta nel modello, come indirizzo `data:`.
pub fn thumbnail_data_url(path: &Path, info: &VrmInfo) -> Result<String> {
    use base64::Engine as _;
    let thumb = info
        .thumbnail
        .as_ref()
        .ok_or_else(|| Error::msg("Il modello VRM non ha una miniatura."))?;
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(thumb.offset))?;
    let mut bytes = vec![0u8; thumb.length as usize];
    file.read_exact(&mut bytes)?;
    Ok(format!(
        "data:{};base64,{}",
        thumb.mime,
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un VRM finto: un GLB con il JSON dato e un pezzo binario.
    pub(crate) fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut json = json.as_bytes().to_vec();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut bin = bin.to_vec();
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    pub(crate) const VRM1: &str = r#"{
        "asset": {"version": "2.0"},
        "images": [{"bufferView": 0, "mimeType": "image/png"}],
        "bufferViews": [{"buffer": 0, "byteOffset": 4, "byteLength": 8}],
        "extensions": {"VRMC_vrm": {
            "specVersion": "1.0",
            "meta": {"name": "Neve", "authors": ["Io", " "], "licenseUrl": "https://vrm.dev/licenses/1.0/",
                     "avatarPermission": "everyone", "allowRedistribution": false, "thumbnailImage": 0},
            "expressions": {"preset": {"happy": {}, "aa": {}, "blink": {}}, "custom": {"arrabbiata": {}}}
        }}
    }"#;

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("personaily-vrm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn vrm_1_condizioni_espressioni_e_miniatura() {
        let path = write("uno.vrm", &glb(VRM1, b"xxxx\x89PNGfake"));
        let info = inspect(&path).unwrap();
        assert_eq!(info.version, "1.0");
        assert_eq!(info.title, "Neve");
        assert_eq!(info.authors, vec!["Io"]);
        assert_eq!(info.expressions, vec!["aa", "arrabbiata", "blink", "happy"]);
        assert!(info.terms.contains(&VrmTerm {
            key: "allowRedistribution".into(),
            value: "false".into()
        }));
        let url = thumbnail_data_url(&path, &info).unwrap();
        assert_eq!(url, "data:image/png;base64,iVBOR2Zha2U=");
    }

    #[test]
    fn vrm_0_nomi_delle_espressioni_come_in_three_vrm() {
        let json = r#"{"extensions": {"VRM": {
            "meta": {"title": "Vecchio", "author": "Lei", "allowedUserName": "OnlyAuthor", "licenseName": "CC_BY"},
            "blendShapeMaster": {"blendShapeGroups": [
                {"name": "Joy", "presetName": "joy"}, {"name": "A", "presetName": "a"},
                {"name": "Smug", "presetName": "unknown"}
            ]}
        }}}"#;
        let info = inspect(&write("zero.vrm", &glb(json, b""))).unwrap();
        assert_eq!(info.version, "0.x");
        assert_eq!(info.authors, vec!["Lei"]);
        assert_eq!(info.expressions, vec!["Smug", "aa", "happy"]);
        assert_eq!(info.terms[0].key, "allowedUserName");
        assert!(info.thumbnail.is_none());
    }

    #[test]
    fn non_vrm_rifiutati() {
        assert!(inspect(&write("testo.vrm", b"non sono un glb, davvero")).is_err());
        let gltf = glb(r#"{"asset": {"version": "2.0"}}"#, b"");
        assert!(inspect(&write("gltf.vrm", &gltf)).is_err());
        // Una miniatura che esce dal pezzo binario si ignora.
        let broken = VRM1.replace("\"byteLength\": 8", "\"byteLength\": 800");
        let info = inspect(&write("rotto.vrm", &glb(&broken, b"xxxx"))).unwrap();
        assert!(info.thumbnail.is_none());
    }
}
