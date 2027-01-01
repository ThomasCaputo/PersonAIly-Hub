//! I personaggi del companion sul desktop (ADR 0033).
//!
//! Un personaggio è un **pacchetto**: una cartella con `companion.json` e i
//! suoi file: un'immagine per ogni stato oppure un modello 3D VRM, e se
//! vuole una voce Piper.
//! L'utente li importa da una cartella o da un `.zip`, li modifica dall'app e
//! li esporta per condividerli. Un pacchetto è solo dati: niente script né
//! HTML, ogni percorso resta dentro la cartella, le immagini hanno un limite
//! di dimensione. Pino, il personaggio di base, è un pacchetto come gli altri,
//! incluso nell'eseguibile (generato da `scripts/companion-pino.mjs`).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::bundle;
pub use crate::companion_profile::Profile;
use crate::error::{Error, Result};
use crate::voice::{self, VoiceEngine, VoiceRef};
use crate::vrm::{self, VrmInfo};

pub const COMPANIONS_DIR: &str = "companions";
pub const MANIFEST: &str = "companion.json";
/// Il personaggio di base, incluso nell'app.
pub const BUILTIN_ID: &str = "pino";
/// La sola versione del formato che l'app legge.
pub const FORMAT: u32 = 1;

/// Gli stati che un avatar a immagini può disegnare. Serve solo `idle`: gli
/// altri, se mancano, ricadono su uno vicino (vedi [`fallback`]).
pub const STATES: &[&str] = &[
    "idle",
    "walk",
    "sit",
    "bored",
    "sleep",
    "drag",
    "listen",
    "think",
    "talk",
    "mouthOpen",
    "mouthClosed",
    "happy",
    "sad",
    "surprised",
    "noLook",
    // Fase 4: saluta quando torni.
    "wave",
    // Altri modi di stare seduti e il gesto di indicare: se mancano, "sit" e "talk".
    "sitWatch",
    "sitCross",
    "sitSide",
    "sitHug",
    "point",
];

/// Lo stato da usare quando un pacchetto non ha `state`.
pub fn fallback(state: &str) -> Option<&'static str> {
    Some(match state {
        "bored" => "sit",
        "drag" => "surprised",
        "wave" | "pat" => "happy",
        "sitWatch" | "sitCross" | "sitSide" | "sitHug" => "sit",
        "point" => "talk",
        "idle" => return None,
        _ => "idle",
    })
}

const IMAGE_EXTENSIONS: &[&str] = &["png", "apng", "gif", "webp", "svg", "jpg", "jpeg"];
/// Un'immagine passa all'interfaccia intera: oltre questo è troppo.
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_EMOTIONS: usize = 20;
const MAX_NAME_CHARS: usize = 40;
const MAX_PERSONALITY_CHARS: usize = 8000;

const LIMITS: bundle::Limits = bundle::Limits {
    files: 200,
    bytes: 300 * 1024 * 1024,
    too_big: "Il personaggio è troppo grande: al massimo 200 file e 300 MB.",
};
const NO_COMPANION: &str = "Nella cartella o nello zip scelto non c'è un file companion.json.";

// ── Formato ─────────────────────────────────────────────────────────────

/// Il contenuto di `companion.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Le condizioni d'uso scritte da chi ha fatto il personaggio.
    #[serde(default)]
    pub license: String,
    /// Il carattere: il prompt di sistema del companion.
    #[serde(default)]
    pub personality: String,
    pub avatar: Avatar,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<PackVoice>,
    /// La scheda del personaggio (fase 4): diventa prompt accanto al carattere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
}

/// L'aspetto del personaggio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Avatar {
    /// Un'immagine (anche animata) per ogni stato.
    #[serde(rename_all = "camelCase")]
    Images {
        /// Stato (uno di [`STATES`]) → file.
        states: BTreeMap<String, String>,
        /// Emozioni in più che il modello può usare: nome → file.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        emotions: BTreeMap<String, String>,
        /// Da che parte guarda l'immagine `walk`: l'app la specchia quando
        /// il personaggio cammina dall'altra.
        #[serde(default)]
        walk_facing: Facing,
    },
    /// Un modello 3D VRM (fase 5 dell'ADR 0033), disegnato con three-vrm.
    #[serde(rename_all = "camelCase")]
    Vrm {
        file: String,
        /// Emozione → espressione del modello. Felice, triste e sorpreso
        /// usano da sole `happy`, `sad` e `surprised` se il modello le ha;
        /// qui si cambiano e se ne aggiungono altre.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        emotions: BTreeMap<String, String>,
    },
}

/// Le emozioni di sempre, con lo stesso nome dello stato che disegnano.
const BASE_EMOTIONS: &[&str] = &["happy", "sad", "surprised"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    #[default]
    Front,
    Left,
    Right,
}

/// La voce del personaggio: una delle voci dell'app, oppure una voce Piper
/// inclusa nel pacchetto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackVoice {
    #[serde(flatten)]
    pub source: VoiceSource,
    /// Velocità: 1 = normale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VoiceSource {
    /// Una voce di Windows o del catalogo Piper dell'app.
    App {
        #[serde(flatten)]
        voice: VoiceRef,
    },
    /// Una voce Piper (o VITS) nel formato di sherpa-onnx, nel pacchetto: il
    /// modello `.onnx` con i metadati di sherpa-onnx, `tokens.txt` e, se
    /// serve, la cartella `espeak-ng-data` (altrimenti si usa quella di una
    /// voce Piper scaricata dall'app).
    #[serde(rename_all = "camelCase")]
    Piper {
        model: String,
        tokens: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        espeak_data: Option<String>,
    },
    /// Un campione audio (WAV) incluso nel pacchetto, usato con Pocket TTS.
    #[serde(rename_all = "camelCase")]
    Sample { audio: String },
}

/// Un personaggio come lo vede l'interfaccia.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionInfo {
    pub id: String,
    pub builtin: bool,
    /// Il contenuto letto; `None` se il pacchetto è rovinato (vedi `error`).
    pub manifest: Option<Manifest>,
    pub error: Option<String>,
    /// L'utente ha già visto questo carattere (o l'ha scritto lui).
    pub personality_reviewed: bool,
}

/// Le immagini di un personaggio, pronte per la finestra del companion.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarImages {
    pub id: String,
    pub name: String,
    pub walk_facing: Facing,
    /// Stato → immagine come indirizzo `data:`.
    pub states: BTreeMap<String, String>,
    pub emotions: BTreeMap<String, String>,
}

/// Un personaggio VRM, per la finestra del companion: il modello si chiede a
/// parte con [`vrm_bytes`], perché è grande e binario.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarVrm {
    pub id: String,
    pub name: String,
    /// Emozione → espressione del modello (solo quelle scelte nel pacchetto).
    pub emotions: BTreeMap<String, String>,
}

/// L'aspetto di un personaggio, pronto per la finestra del companion.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AvatarData {
    Images(AvatarImages),
    Vrm(AvatarVrm),
}

// ── Il personaggio di base ──────────────────────────────────────────────

macro_rules! pino {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/companions/pino/", $name)))),*]
    };
}

const BUILTIN_FILES: &[(&str, &[u8])] = pino!(
    "companion.json",
    "idle.svg",
    "walk.svg",
    "sit.svg",
    "bored.svg",
    "sleep.svg",
    "drag.svg",
    "listen.svg",
    "think.svg",
    "talk.svg",
    "mouth-open.svg",
    "mouth-closed.svg",
    "happy.svg",
    "sad.svg",
    "surprised.svg",
    "no-look.svg",
    "wave.svg",
);

/// Da dove si leggono i file di un personaggio.
enum Source {
    Builtin,
    Dir(PathBuf),
}

impl Source {
    fn read(&self, relative: &str, limit: u64) -> Result<Vec<u8>> {
        match self {
            Source::Builtin => BUILTIN_FILES
                .iter()
                .find(|(name, _)| *name == relative)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| Error::msg(format!("Manca il file {relative}."))),
            Source::Dir(dir) => {
                let path = inside(dir, relative)?;
                let meta = std::fs::symlink_metadata(&path)
                    .map_err(|_| Error::msg(format!("Manca il file {relative}.")))?;
                if !meta.is_file() {
                    return Err(Error::msg(format!("Manca il file {relative}.")));
                }
                if meta.len() > limit {
                    return Err(Error::msg(format!(
                        "Il file {relative} è troppo grande (al massimo {} MB).",
                        limit / (1024 * 1024)
                    )));
                }
                let mut bytes = Vec::new();
                std::fs::File::open(&path)?
                    .take(limit + 1)
                    .read_to_end(&mut bytes)?;
                Ok(bytes)
            }
        }
    }

    fn exists(&self, relative: &str) -> bool {
        match self {
            Source::Builtin => BUILTIN_FILES.iter().any(|(name, _)| *name == relative),
            Source::Dir(dir) => inside(dir, relative)
                .ok()
                .and_then(|p| std::fs::symlink_metadata(p).ok())
                .is_some_and(|m| m.is_file()),
        }
    }

    /// Tutti i file, relativi alla radice del pacchetto, con `/`.
    fn files(&self) -> Vec<String> {
        match self {
            Source::Builtin => BUILTIN_FILES.iter().map(|(n, _)| n.to_string()).collect(),
            Source::Dir(dir) => bundle::files_in(dir)
                .into_iter()
                .filter_map(|p| {
                    let parts: Vec<_> = p
                        .components()
                        .map(|c| c.as_os_str().to_str().map(str::to_string))
                        .collect::<Option<_>>()?;
                    Some(parts.join("/"))
                })
                .collect(),
        }
    }
}

/// Un percorso relativo del pacchetto, dentro la sua cartella.
fn inside(dir: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    let safe = !relative.is_empty()
        && !relative.contains('\\')
        && path.components().all(|c| matches!(c, Component::Normal(_)));
    if !safe {
        return Err(Error::msg(format!(
            "Percorso non valido nel personaggio: {relative}"
        )));
    }
    Ok(dir.join(path))
}

fn extension(file: &str) -> String {
    Path::new(file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn image_mime(file: &str) -> Option<&'static str> {
    Some(match extension(file).as_str() {
        "png" | "apng" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    })
}

// ── Lettura e controlli ─────────────────────────────────────────────────

fn parse(bytes: &[u8]) -> Result<Manifest> {
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Error::msg("companion.json è troppo grande."));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::msg("companion.json non è un testo UTF-8."))?;
    let manifest: Manifest = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| Error::msg(format!("companion.json non valido: {e}")))?;
    if manifest.format != FORMAT {
        return Err(Error::msg(
            "Questo personaggio usa un formato più nuovo: aggiorna l'app.",
        ));
    }
    Ok(manifest)
}

/// Un nome di emozione: lettere, cifre, `-` e `_`, fino a 24 caratteri.
fn valid_emotion(name: &str) -> bool {
    let len = name.chars().count();
    (1..=24).contains(&len)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Il nome di un'espressione di un VRM: testo semplice, senza a capo.
fn valid_expression(name: &str) -> bool {
    let len = name.chars().count();
    (1..=64).contains(&len) && !name.chars().any(char::is_control)
}

fn check_image(source: &Source, what: &str, file: &str) -> Result<()> {
    if image_mime(file).is_none() {
        return Err(Error::msg(format!(
            "L'immagine di «{what}» ({file}) non è PNG, GIF, WebP, SVG o JPEG."
        )));
    }
    if let Source::Dir(dir) = source {
        inside(dir, file)?;
    }
    if !source.exists(file) {
        return Err(Error::msg(format!("Manca il file {file}.")));
    }
    if let Source::Dir(dir) = source
        && std::fs::metadata(dir.join(file))
            .map(|m| m.len())
            .unwrap_or(0)
            > MAX_IMAGE_BYTES
    {
        return Err(Error::msg(format!(
            "L'immagine {file} è troppo grande (al massimo 20 MB)."
        )));
    }
    Ok(())
}

/// Controlla un personaggio: testi, stati, immagini e voce.
fn validate(source: &Source, manifest: &Manifest) -> Result<()> {
    let name = manifest.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(Error::msg(
            "Il nome del personaggio va da 1 a 40 caratteri.",
        ));
    }
    if manifest.description.chars().count() > 300
        || manifest.author.chars().count() > 100
        || manifest.license.chars().count() > 2000
    {
        return Err(Error::msg(
            "Descrizione, autore o condizioni d'uso sono troppo lunghi.",
        ));
    }
    if manifest.personality.chars().count() > MAX_PERSONALITY_CHARS {
        return Err(Error::msg(
            "Il carattere è troppo lungo: al massimo 8000 caratteri.",
        ));
    }
    if let Some(profile) = &manifest.profile {
        profile.validate()?;
    }
    match &manifest.avatar {
        Avatar::Images {
            states, emotions, ..
        } => {
            if !states.contains_key("idle") {
                return Err(Error::msg(
                    "Manca l'immagine dello stato «idle» (fermo), l'unica obbligatoria.",
                ));
            }
            if let Some(unknown) = states.keys().find(|k| !STATES.contains(&k.as_str())) {
                return Err(Error::msg(format!("Stato sconosciuto: «{unknown}».")));
            }
            if emotions.len() > MAX_EMOTIONS {
                return Err(Error::msg("Al massimo 20 emozioni in più."));
            }
            if let Some(bad) = emotions.keys().find(|k| !valid_emotion(k)) {
                return Err(Error::msg(format!(
                    "Nome di emozione non valido: «{bad}» (lettere, cifre, - e _, fino a 24)."
                )));
            }
            for (what, file) in states.iter().chain(emotions) {
                check_image(source, what, file)?;
            }
        }
        Avatar::Vrm { file, emotions } => {
            if extension(file) != "vrm" {
                return Err(Error::msg(format!(
                    "Il modello 3D del personaggio ({file}) non è un file .vrm."
                )));
            }
            if let Source::Dir(dir) = source {
                inside(dir, file)?;
            }
            if !source.exists(file) {
                return Err(Error::msg(format!("Manca il file {file}.")));
            }
            if emotions.len() > MAX_EMOTIONS + BASE_EMOTIONS.len() {
                return Err(Error::msg("Al massimo 20 emozioni in più."));
            }
            for (name, expression) in emotions {
                if !valid_emotion(name) {
                    return Err(Error::msg(format!(
                        "Nome di emozione non valido: «{name}» (lettere, cifre, - e _, fino a 24)."
                    )));
                }
                if !valid_expression(expression) {
                    return Err(Error::msg(format!(
                        "Espressione del modello non valida per «{name}»."
                    )));
                }
            }
        }
    }
    if let Some(voice) = &manifest.voice {
        if let Some(rate) = voice.rate
            && !(0.5..=2.0).contains(&rate)
        {
            return Err(Error::msg("La velocità della voce va da 0,5 a 2."));
        }
        match &voice.source {
            VoiceSource::App { voice: v } => {
                if v.id.trim().is_empty() || v.id.len() > 300 {
                    return Err(Error::msg("Voce del personaggio non valida."));
                }
                if matches!(
                    v.engine,
                    VoiceEngine::Piper | VoiceEngine::Sample | VoiceEngine::Custom
                ) && !voice::is_safe_id(&v.id)
                {
                    return Err(Error::msg("Identificatore della voce non valido."));
                }
                if v.engine == VoiceEngine::Piper && voice::piper_voice(&v.id).is_none() {
                    return Err(Error::msg("Voce Piper sconosciuta."));
                }
            }
            VoiceSource::Piper {
                model,
                tokens,
                espeak_data,
            } => {
                if extension(model) != "onnx" || extension(tokens) != "txt" {
                    return Err(Error::msg(
                        "La voce Piper del personaggio è un modello .onnx con il suo tokens.txt.",
                    ));
                }
                for file in [model, tokens] {
                    if let Source::Dir(dir) = source {
                        inside(dir, file)?;
                    }
                    if !source.exists(file) {
                        return Err(Error::msg(format!("Manca il file {file}.")));
                    }
                }
                if let (Some(data), Source::Dir(dir)) = (espeak_data, source) {
                    let p = inside(dir, data)?;
                    let is_real_dir = std::fs::symlink_metadata(&p)
                        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir());
                    if !is_real_dir {
                        return Err(Error::msg(format!("Manca la cartella {data}.")));
                    }
                }
            }
            VoiceSource::Sample { audio } => {
                if extension(audio) != "wav" {
                    return Err(Error::msg(
                        "La voce campionata del personaggio deve essere un file .wav.",
                    ));
                }
                if let Source::Dir(dir) = source {
                    inside(dir, audio)?;
                }
                if !source.exists(audio) {
                    return Err(Error::msg(format!("Manca il file {audio}.")));
                }
            }
        }
    }
    Ok(())
}

fn read_manifest(source: &Source) -> Result<Manifest> {
    let manifest = parse(&source.read(MANIFEST, MAX_MANIFEST_BYTES)?)?;
    validate(source, &manifest)?;
    Ok(manifest)
}

/// L'impronta di un carattere, per ricordare che l'utente l'ha visto.
pub fn personality_hash(personality: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(personality.trim().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Il personaggio ha una scheda non vuota.
fn has_profile(manifest: &Manifest) -> bool {
    manifest.profile.as_ref().is_some_and(|p| !p.is_empty())
}

/// L'impronta di tutto ciò che diventa prompt: il carattere e la scheda. Senza
/// scheda è quella del solo carattere, così i personaggi già visti restano visti.
pub fn character_hash(manifest: &Manifest) -> String {
    match manifest.profile.as_ref().filter(|p| !p.is_empty()) {
        None => personality_hash(&manifest.personality),
        Some(profile) => personality_hash(&format!(
            "{}\n\u{0}{}",
            manifest.personality.trim(),
            serde_json::to_string(profile).unwrap_or_default()
        )),
    }
}

// ── I personaggi installati ─────────────────────────────────────────────

/// Un identificatore valido: il nome di una cartella in `companions/`.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
}

fn source_of(dir: &Path, id: &str) -> Result<Source> {
    if id == BUILTIN_ID {
        return Ok(Source::Builtin);
    }
    if !valid_id(id) {
        return Err(Error::msg("Personaggio sconosciuto."));
    }
    let path = dir.join(id);
    if !path.is_dir() {
        return Err(Error::msg("Personaggio sconosciuto."));
    }
    Ok(Source::Dir(path))
}

/// Il personaggio di base e quelli in `dir`, anche quelli rovinati.
pub fn list(dir: &Path, reviewed: &BTreeMap<String, String>) -> Vec<CompanionInfo> {
    let info = |id: String, builtin: bool, result: Result<Manifest>| {
        let (manifest, error) = match result {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let personality_reviewed = builtin
            || manifest.as_ref().is_some_and(|m| {
                (m.personality.trim().is_empty() && !has_profile(m))
                    || reviewed.get(&id) == Some(&character_hash(m))
            });
        CompanionInfo {
            id,
            builtin,
            manifest,
            error,
            personality_reviewed,
        }
    };
    let mut out = vec![info(
        BUILTIN_ID.into(),
        true,
        read_manifest(&Source::Builtin),
    )];
    let mut ids: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| valid_id(id) && id != BUILTIN_ID)
        .collect();
    ids.sort();
    for id in ids {
        let result = read_manifest(&Source::Dir(dir.join(&id)));
        out.push(info(id, false, result));
    }
    out
}

/// Il contenuto di un personaggio valido.
pub fn manifest(dir: &Path, id: &str) -> Result<Manifest> {
    read_manifest(&source_of(dir, id)?)
}

fn data_url(source: &Source, file: &str) -> Result<String> {
    let mime = image_mime(file).unwrap_or("application/octet-stream");
    let bytes = source.read(file, MAX_IMAGE_BYTES)?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Solo l'immagine "fermo", per l'anteprima nell'elenco: le altre possono
/// essere GIF di qualche MB e servono solo modificando il personaggio.
/// Per un VRM, la miniatura scritta nel modello.
pub fn preview(dir: &Path, id: &str) -> Result<String> {
    let source = source_of(dir, id)?;
    let manifest = read_manifest(&source)?;
    match &manifest.avatar {
        Avatar::Images { states, .. } => data_url(&source, &states["idle"]),
        Avatar::Vrm { file, .. } => {
            let path = vrm_path(&source, file)?;
            vrm::thumbnail_data_url(&path, &vrm::inspect(&path)?)
        }
    }
}

/// Il percorso del VRM di un personaggio installato.
fn vrm_path(source: &Source, file: &str) -> Result<PathBuf> {
    match source {
        Source::Dir(dir) => inside(dir, file),
        Source::Builtin => Err(Error::msg("Il personaggio di base non ha un modello VRM.")),
    }
}

/// Il VRM di un personaggio: le informazioni scritte nel modello.
pub fn vrm_info(dir: &Path, id: &str) -> Result<VrmInfo> {
    let source = source_of(dir, id)?;
    let manifest = read_manifest(&source)?;
    let Avatar::Vrm { file, .. } = &manifest.avatar else {
        return Err(Error::msg("Questo personaggio non ha un modello VRM."));
    };
    vrm::inspect(&vrm_path(&source, file)?)
}

/// Il file VRM intero, per disegnarlo nella finestra del companion.
pub fn vrm_bytes(dir: &Path, id: &str) -> Result<Vec<u8>> {
    let source = source_of(dir, id)?;
    let manifest = read_manifest(&source)?;
    let Avatar::Vrm { file, .. } = &manifest.avatar else {
        return Err(Error::msg("Questo personaggio non ha un modello VRM."));
    };
    source.read(file, vrm::MAX_VRM_BYTES)
}

/// L'aspetto del personaggio per la finestra: immagini o VRM.
pub fn avatar(dir: &Path, id: &str) -> Result<AvatarData> {
    let manifest = manifest(dir, id)?;
    match manifest.avatar {
        Avatar::Images { .. } => avatar_images(dir, id).map(AvatarData::Images),
        Avatar::Vrm { emotions, .. } => Ok(AvatarData::Vrm(AvatarVrm {
            id: id.to_string(),
            name: manifest.name,
            emotions,
        })),
    }
}

/// Il personaggio ha un modello VRM (la sua finestra è più alta).
pub fn is_vrm(dir: &Path, id: &str) -> bool {
    manifest(dir, id).is_ok_and(|m| matches!(m.avatar, Avatar::Vrm { .. }))
}

/// Le immagini di un personaggio, come indirizzi `data:`.
pub fn avatar_images(dir: &Path, id: &str) -> Result<AvatarImages> {
    let source = source_of(dir, id)?;
    let manifest = read_manifest(&source)?;
    let Avatar::Images {
        states,
        emotions,
        walk_facing,
    } = &manifest.avatar
    else {
        return Err(Error::msg(
            "Questo personaggio non ha un avatar a immagini.",
        ));
    };
    let data_url = |file: &str| data_url(&source, file);
    let mut out = AvatarImages {
        id: id.to_string(),
        name: manifest.name.clone(),
        walk_facing: *walk_facing,
        states: BTreeMap::new(),
        emotions: BTreeMap::new(),
    };
    for (state, file) in states {
        out.states.insert(state.clone(), data_url(file)?);
    }
    for (emotion, file) in emotions {
        out.emotions.insert(emotion.clone(), data_url(file)?);
    }
    Ok(out)
}

/// Un identificatore libero in `dir` a partire dal nome.
fn new_id(dir: &Path, name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().to_lowercase().chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c => c,
        };
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 32 {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    let base = if slug.is_empty() { "companion" } else { slug };
    let mut id = base.to_string();
    let mut n = 2;
    while id == BUILTIN_ID || dir.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Esito di un'importazione: installato, oppure esiste già uno con lo
/// stesso nome (e non si è chiesto di sostituirlo).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub installed: Option<CompanionInfo>,
    /// L'identificatore del personaggio con lo stesso nome.
    pub existing: Option<String>,
}

/// Il personaggio installato con questo nome, se c'è.
fn same_name(dir: &Path, name: &str) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    list(dir, &BTreeMap::new())
        .into_iter()
        .filter(|c| !c.builtin)
        .find(|c| {
            c.manifest
                .as_ref()
                .is_some_and(|m| m.name.trim().to_lowercase() == wanted)
        })
        .map(|c| c.id)
}

/// Importa un personaggio da una cartella o da un `.zip`. Con `replace`
/// prende il posto di quello con lo stesso nome (che mantiene l'identificatore).
pub fn import(dir: &Path, source: &Path, replace: bool) -> Result<ImportOutcome> {
    let has_extension = |ext: &str| {
        source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    let (is_zip, is_vrm) = (has_extension("zip"), has_extension("vrm"));
    if !is_zip && !is_vrm && !source.join(MANIFEST).is_file() {
        return Err(Error::msg(NO_COMPANION));
    }
    let staged = bundle::staging_dir(dir)?;
    let result = (|| {
        if is_vrm {
            stage_vrm(source, &staged)?;
        } else if is_zip {
            bundle::extract_zip(
                source,
                &staged,
                &[MANIFEST],
                &LIMITS,
                NO_COMPANION,
                "Lo zip contiene più personaggi: importali uno alla volta.",
            )?;
        } else {
            bundle::copy_folder(source, &staged, &LIMITS)?;
        }
        let manifest = read_manifest(&Source::Dir(staged.clone()))?;
        // Il modello di un pacchetto si legge tutto una volta, qui: dopo
        // basta controllare che il file ci sia.
        if let Avatar::Vrm { file, .. } = &manifest.avatar {
            vrm::inspect(&inside(&staged, file)?)?;
        }
        let existing = same_name(dir, &manifest.name);
        let id = match (&existing, replace) {
            (Some(id), true) => {
                std::fs::remove_dir_all(dir.join(id))?;
                id.clone()
            }
            (Some(id), false) => {
                return Ok(ImportOutcome {
                    installed: None,
                    existing: Some(id.clone()),
                });
            }
            (None, _) => new_id(dir, &manifest.name),
        };
        std::fs::rename(&staged, dir.join(&id))?;
        Ok(ImportOutcome {
            installed: Some(CompanionInfo {
                id,
                builtin: false,
                manifest: Some(manifest),
                error: None,
                personality_reviewed: false,
            }),
            existing: None,
        })
    })();
    let _ = std::fs::remove_dir_all(&staged);
    result
}

/// Il nome del modello dentro un pacchetto fatto da un `.vrm`.
const VRM_FILE: &str = "model.vrm";

/// Un pacchetto nuovo intorno a un `.vrm`: nome e autore presi dal modello,
/// carattere vuoto (lo scrive l'utente). Le condizioni d'uso restano nel
/// modello e l'app le mostra da lì.
fn stage_vrm(source: &Path, staged: &Path) -> Result<()> {
    let info = vrm::inspect(source)?;
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("VRM")
        .trim()
        .to_string();
    let mut name = if info.title.is_empty() {
        stem
    } else {
        info.title.clone()
    };
    if name.is_empty() {
        name = "VRM".into();
    }
    name = name.chars().take(MAX_NAME_CHARS).collect();
    std::fs::copy(source, staged.join(VRM_FILE))?;
    let manifest = Manifest {
        format: FORMAT,
        name,
        description: String::new(),
        author: info.authors.join(", ").chars().take(100).collect(),
        license: String::new(),
        personality: String::new(),
        profile: None,
        avatar: Avatar::Vrm {
            file: VRM_FILE.into(),
            emotions: BTreeMap::new(),
        },
        voice: None,
    };
    write_manifest(staged, &manifest)
}

/// Mette un altro `.vrm` al posto del modello di un personaggio VRM. Le
/// emozioni scelte restano (quelle che il modello nuovo non ha non fanno niente).
pub fn set_vrm(dir: &Path, id: &str, model: &Path) -> Result<Manifest> {
    let path = user_dir(dir, id)?;
    let source = Source::Dir(path.clone());
    let mut manifest = read_manifest(&source)?;
    let Avatar::Vrm { file, .. } = &mut manifest.avatar else {
        return Err(Error::msg("Questo personaggio non ha un modello VRM."));
    };
    if !model
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("vrm"))
    {
        return Err(Error::msg("Scegli un modello .vrm."));
    }
    vrm::inspect(model)?;
    let old = file.clone();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let new = format!("model-{stamp}.vrm");
    std::fs::copy(model, path.join(&new))?;
    *file = new.clone();
    if let Err(e) = validate(&source, &manifest).and_then(|_| write_manifest(&path, &manifest)) {
        let _ = std::fs::remove_file(path.join(&new));
        return Err(e);
    }
    if old != new
        && let Ok(old_path) = inside(&path, &old)
    {
        let _ = std::fs::remove_file(old_path);
    }
    Ok(manifest)
}

/// Lega un'emozione a un'espressione del modello VRM, o la toglie (`None`).
pub fn set_vrm_emotion(
    dir: &Path,
    id: &str,
    emotion: &str,
    expression: Option<&str>,
) -> Result<Manifest> {
    let path = user_dir(dir, id)?;
    let source = Source::Dir(path.clone());
    let mut manifest = read_manifest(&source)?;
    let Avatar::Vrm { emotions, .. } = &mut manifest.avatar else {
        return Err(Error::msg("Questo personaggio non ha un modello VRM."));
    };
    if !valid_emotion(emotion) {
        return Err(Error::msg(format!(
            "Nome di emozione non valido: «{emotion}» (lettere, cifre, - e _, fino a 24)."
        )));
    }
    match expression.map(str::trim).filter(|e| !e.is_empty()) {
        Some(expression) => {
            let extra = emotions
                .keys()
                .filter(|k| !BASE_EMOTIONS.contains(&k.as_str()))
                .count();
            if !emotions.contains_key(emotion)
                && !BASE_EMOTIONS.contains(&emotion)
                && extra >= MAX_EMOTIONS
            {
                return Err(Error::msg("Al massimo 20 emozioni in più."));
            }
            emotions.insert(emotion.to_string(), expression.to_string());
        }
        None => {
            emotions.remove(emotion);
        }
    }
    validate(&source, &manifest)?;
    write_manifest(&path, &manifest)?;
    Ok(manifest)
}

/// Aggiorna la voce del personaggio nel suo `companion.json` (solo personaggi non di base).
pub fn set_voice(dir: &Path, id: &str, voice: Option<PackVoice>) -> Result<Manifest> {
    if id == BUILTIN_ID {
        return Err(Error::msg(
            "Il personaggio di base non si modifica: duplicalo prima.",
        ));
    }
    let path = package_dir(dir, id)?;
    let source = Source::Dir(path.clone());
    let mut manifest = read_manifest(&source)?;
    manifest.voice = voice;
    validate(&source, &manifest)?;
    write_manifest(&path, &manifest)?;
    Ok(manifest)
}

/// Scrive il personaggio in un `.zip`, dentro una cartella con il suo nome.
/// `extra` sono file in più da mettere nel pacchetto (la memoria, se
/// l'utente sceglie di includerla).
pub fn export(dir: &Path, id: &str, dest: &Path, extra: &[(&str, Vec<u8>)]) -> Result<()> {
    let source = source_of(dir, id)?;
    read_manifest(&source)?;
    let mut partial_os = dest.as_os_str().to_os_string();
    partial_os.push(".part");
    let partial = PathBuf::from(partial_os);
    if std::fs::symlink_metadata(&partial).is_ok() {
        let _ = std::fs::remove_file(&partial);
    }
    let zip_error =
        |e: zip::result::ZipError| Error::msg(format!("esportazione non riuscita: {e}"));
    let result = (|| {
        let mut zip = zip::ZipWriter::new(crate::instance::create_private_file(&partial)?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for file in source.files() {
            if file.split('/').any(|part| part.starts_with(".import-"))
                || extra.iter().any(|(name, _)| *name == file)
            {
                continue;
            }
            let bytes = source.read(&file, LIMITS.bytes)?;
            zip.start_file(format!("{id}/{file}"), options)
                .map_err(zip_error)?;
            zip.write_all(&bytes)?;
        }
        for (name, bytes) in extra {
            if name.is_empty()
                || name.contains('\\')
                || !Path::new(name)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                return Err(Error::msg("Nome di file extra non valido nell'esportazione."));
            }
            zip.start_file(format!("{id}/{name}"), options)
                .map_err(zip_error)?;
            zip.write_all(bytes)?;
        }
        zip.finish().map_err(zip_error)?;
        std::fs::rename(&partial, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// Copia un personaggio (anche quello di base) in uno nuovo, da modificare.
pub fn duplicate(dir: &Path, id: &str, copy_suffix: &str) -> Result<String> {
    let source = source_of(dir, id)?;
    let mut manifest = read_manifest(&source)?;
    std::fs::create_dir_all(dir)?;
    let staged = bundle::staging_dir(dir)?;
    let result = (|| {
        for file in source.files() {
            let target = inside(&staged, &file)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(target, source.read(&file, LIMITS.bytes)?)?;
        }
        let mut name = format!("{} {copy_suffix}", manifest.name.trim());
        if name.chars().count() > MAX_NAME_CHARS {
            name = name.chars().take(MAX_NAME_CHARS).collect();
        }
        manifest.name = name;
        write_manifest(&staged, &manifest)?;
        let new = new_id(dir, &manifest.name);
        std::fs::rename(&staged, dir.join(&new))?;
        Ok(new)
    })();
    let _ = std::fs::remove_dir_all(&staged);
    result
}

fn write_manifest(dir: &Path, manifest: &Manifest) -> Result<()> {
    let mut json = serde_json::to_string_pretty(manifest)?;
    json.push('\n');
    let tmp = dir.join(".companion.json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, dir.join(MANIFEST))?;
    Ok(())
}

fn user_dir(dir: &Path, id: &str) -> Result<PathBuf> {
    if id == BUILTIN_ID {
        return Err(Error::msg(
            "Il personaggio di base non si modifica: duplicalo e modifica la copia.",
        ));
    }
    match source_of(dir, id)? {
        Source::Dir(path) => Ok(path),
        Source::Builtin => unreachable!(),
    }
}

/// I testi di un personaggio modificabili dall'app.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionText {
    pub name: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub personality: String,
    /// La scheda; vuota o assente = nessuna.
    #[serde(default)]
    pub profile: Option<Profile>,
}

/// Cambia nome, descrizione, autore, condizioni, carattere e scheda.
pub fn save_text(dir: &Path, id: &str, text: &CompanionText) -> Result<Manifest> {
    let path = user_dir(dir, id)?;
    let source = Source::Dir(path.clone());
    let mut manifest = read_manifest(&source)?;
    manifest.name = text.name.trim().to_string();
    manifest.description = text.description.trim().to_string();
    manifest.author = text.author.trim().to_string();
    manifest.license = text.license.trim().to_string();
    manifest.personality = text.personality.trim().to_string();
    manifest.profile = text
        .profile
        .clone()
        .map(Profile::normalized)
        .filter(|p| !p.is_empty());
    validate(&source, &manifest)?;
    write_manifest(&path, &manifest)?;
    Ok(manifest)
}

/// Quale immagine cambiare: uno stato o un'emozione in più.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "name")]
pub enum ImageSlot {
    State(String),
    Emotion(String),
}

/// Mette `image` (un file scelto dall'utente) al posto dell'immagine di uno
/// stato o di un'emozione, oppure la toglie (`None`). Il file si copia nel
/// pacchetto; quello vecchio si cancella se nessun altro lo usa.
pub fn set_image(dir: &Path, id: &str, slot: &ImageSlot, image: Option<&Path>) -> Result<Manifest> {
    let path = user_dir(dir, id)?;
    let source = Source::Dir(path.clone());
    let mut manifest = read_manifest(&source)?;
    let Avatar::Images {
        states, emotions, ..
    } = &mut manifest.avatar
    else {
        return Err(Error::msg(
            "Questo personaggio non ha un avatar a immagini.",
        ));
    };
    let (map, key, prefix) = match slot {
        ImageSlot::State(state) => {
            if !STATES.contains(&state.as_str()) {
                return Err(Error::msg(format!("Stato sconosciuto: «{state}».")));
            }
            if image.is_none() && state == "idle" {
                return Err(Error::msg(
                    "L'immagine dello stato «idle» (fermo) è obbligatoria.",
                ));
            }
            (states, state.clone(), "state")
        }
        ImageSlot::Emotion(name) => {
            if !valid_emotion(name) {
                return Err(Error::msg(format!(
                    "Nome di emozione non valido: «{name}» (lettere, cifre, - e _, fino a 24)."
                )));
            }
            if image.is_some() && !emotions.contains_key(name) && emotions.len() >= MAX_EMOTIONS {
                return Err(Error::msg("Al massimo 20 emozioni in più."));
            }
            (emotions, name.clone(), "emotion")
        }
    };
    let old = map.remove(&key);
    if let Some(image) = image {
        let ext = image
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
            return Err(Error::msg("Scegli un'immagine PNG, GIF, WebP, SVG o JPEG."));
        }
        let meta = std::fs::metadata(image)?;
        if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
            return Err(Error::msg("L'immagine è troppo grande (al massimo 20 MB)."));
        }
        // Un nome nuovo a ogni cambio: l'interfaccia non tiene la vecchia.
        let safe_key: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let file = format!("{prefix}-{safe_key}-{stamp}.{ext}");
        std::fs::copy(image, path.join(&file))?;
        map.insert(key, file);
    }
    validate(&source, &manifest)?;
    write_manifest(&path, &manifest)?;
    // Il file vecchio si toglie solo se nessun altro stato lo usa.
    if let (
        Some(old),
        Avatar::Images {
            states, emotions, ..
        },
    ) = (old, &manifest.avatar)
        && !states.values().chain(emotions.values()).any(|f| *f == old)
        && let Ok(old_path) = inside(&path, &old)
    {
        let _ = std::fs::remove_file(old_path);
    }
    Ok(manifest)
}

/// La cartella di un personaggio installato (non quello di base).
pub fn package_dir(dir: &Path, id: &str) -> Result<PathBuf> {
    match source_of(dir, id)? {
        Source::Dir(path) => Ok(path),
        Source::Builtin => Err(Error::msg("Il personaggio di base non ha file sul disco.")),
    }
}

/// Un modello per sherpa-onnx porta nei metadati almeno `sample_rate`: senza,
/// la libreria chiude il programma invece di dare un errore. Si cerca la
/// parola nel file prima di caricarlo. L'esito si ricorda finché il file
/// non cambia: la voce si risolve a ogni pezzo di una risposta letta.
pub fn has_sherpa_metadata(model: &Path) -> bool {
    type Seen = std::collections::HashMap<PathBuf, (u64, Option<std::time::SystemTime>, bool)>;
    static SEEN: std::sync::OnceLock<std::sync::Mutex<Seen>> = std::sync::OnceLock::new();
    let Ok(meta) = std::fs::metadata(model) else {
        return false;
    };
    let stamp = (meta.len(), meta.modified().ok());
    let seen = SEEN.get_or_init(Default::default);
    if let Some(&(len, modified, found)) = seen.lock().unwrap_or_else(|e| e.into_inner()).get(model)
        && (len, modified) == stamp
    {
        return found;
    }
    let found = scan_for_metadata(model);
    seen.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(model.to_path_buf(), (stamp.0, stamp.1, found));
    found
}

fn scan_for_metadata(model: &Path) -> bool {
    const NEEDLE: &[u8] = b"sample_rate";
    let Ok(mut file) = std::fs::File::open(model) else {
        return false;
    };
    let mut buffer = vec![0u8; 1 << 20];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let Ok(read) = file.read(&mut buffer) else {
            return false;
        };
        if read == 0 {
            return false;
        }
        carry.extend_from_slice(&buffer[..read]);
        if carry.windows(NEEDLE.len()).any(|w| w == NEEDLE) {
            return true;
        }
        let keep = carry.len().saturating_sub(NEEDLE.len());
        carry.drain(..keep);
    }
}

/// Le emozioni che il modello può mostrare, con il segno da scrivere.
/// Felice, triste e sorpreso ci sono sempre (ricadono su "fermo" se manca
/// l'immagine); poi quelle in più del personaggio.
pub fn emotion_tags(manifest: &Manifest, english: bool) -> Vec<String> {
    let mut tags: Vec<String> = if english {
        vec!["happy".into(), "sad".into(), "surprised".into()]
    } else {
        vec!["felice".into(), "triste".into(), "sorpreso".into()]
    };
    let extra = match &manifest.avatar {
        Avatar::Images { emotions, .. } | Avatar::Vrm { emotions, .. } => emotions.keys(),
    };
    tags.extend(
        extra
            .filter(|k| !BASE_EMOTIONS.contains(&k.as_str()))
            .cloned(),
    );
    tags
}

/// Il prompt di sistema del companion: il carattere (solo se l'utente l'ha
/// visto), come mostrare le emozioni e i gesti e parlare nel fumetto. Con
/// `screen` (la vista dello schermo accesa) può anche indicare quello che vede.
pub fn system_prompt(manifest: &Manifest, reviewed: bool, english: bool, screen: bool) -> String {
    let mut out = String::new();
    let profile = manifest
        .profile
        .as_ref()
        .map(|p| p.prompt(manifest.name.trim(), english))
        .unwrap_or_default();
    if reviewed && (!manifest.personality.trim().is_empty() || !profile.is_empty()) {
        if manifest.personality.trim().is_empty() {
            out.push_str(&if english {
                format!(
                    "You are {}, a companion that lives on the user's desktop.\n\n",
                    manifest.name.trim()
                )
            } else {
                format!(
                    "Sei {}, un companion che vive sul desktop dell'utente.\n\n",
                    manifest.name.trim()
                )
            });
        } else {
            out.push_str(manifest.personality.trim());
            out.push_str("\n\n");
        }
        if !profile.is_empty() {
            out.push_str(&profile);
            out.push_str("\n\n");
        }
    } else if english {
        out.push_str(&format!(
            "You are {}, a companion that lives on the user's desktop.\n\n",
            manifest.name.trim()
        ));
    } else {
        out.push_str(&format!(
            "Sei {}, un companion che vive sul desktop dell'utente.\n\n",
            manifest.name.trim()
        ));
    }
    let tags = emotion_tags(manifest, english)
        .iter()
        .map(|t| format!("[{t}]"))
        .collect::<Vec<_>>()
        .join(", ");
    if english {
        out.push_str(&format!(
            "Your replies appear in a speech bubble next to you and may be read aloud: keep them short and conversational, without tables or long lists unless asked. To show an emotion you can start the reply with one of these marks: {tags}. Use at most one. When you greet or say goodbye you can also wave, writing [wave] at the start."
        ));
        if screen {
            out.push_str(" When you talk about something specific you saw on the screen you can point at it, writing [point:x,y] at the start, with x and y as percentages of the screenshot (0,0 top left, 100,100 bottom right); if you don't know exactly where it is, write just [point].");
        }
    } else {
        out.push_str(&format!(
            "Le tue risposte appaiono in un fumetto accanto a te e possono essere lette ad alta voce: tienile brevi e parlate, senza tabelle o lunghi elenchi se non te li chiedono. Per mostrare un'emozione puoi iniziare la risposta con uno di questi segni: {tags}. Usane al massimo uno. Quando saluti o ti congedi puoi anche salutare con la mano, scrivendo [saluta] all'inizio."
        ));
        if screen {
            out.push_str(" Quando parli di qualcosa di preciso che hai visto sullo schermo puoi indicarlo, scrivendo [indica:x,y] all'inizio, con x e y in percentuale della schermata (0,0 in alto a sinistra, 100,100 in basso a destra); se non sai bene dove sta, scrivi solo [indica].");
        }
    }
    out
}

/// Cancella un personaggio installato.
pub fn delete(dir: &Path, id: &str) -> Result<()> {
    let path = user_dir(dir, id)?;
    std::fs::remove_dir_all(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "personaily-companion-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n finto";

    fn write_pack(dir: &Path, json: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(MANIFEST), json).unwrap();
        std::fs::write(dir.join("fermo.png"), PNG).unwrap();
        std::fs::write(dir.join("felice.gif"), PNG).unwrap();
    }

    const SAMPLE: &str = r#"{
        "format": 1, "name": "Neve", "author": "io", "personality": "Sei Neve.",
        "avatar": {"type": "images", "states": {"idle": "fermo.png", "happy": "felice.gif"}},
        "voice": {"type": "app", "engine": "windows", "id": "Elsa", "rate": 1.2}
    }"#;

    #[test]
    fn il_personaggio_di_base_e_valido() {
        let dir = temp_dir("base");
        let all = list(&dir, &BTreeMap::new());
        assert_eq!(all.len(), 1);
        let pino = &all[0];
        assert!(pino.builtin && pino.error.is_none(), "{:?}", pino.error);
        let Avatar::Images { states, .. } = &pino.manifest.as_ref().unwrap().avatar else {
            panic!("immagini");
        };
        // Pino disegna tutti gli stati, tranne i modi di sedersi e il gesto
        // di indicare (ricadono su "sit" e "talk").
        let optional = ["sitWatch", "sitCross", "sitSide", "sitHug", "point"];
        for state in STATES.iter().filter(|s| !optional.contains(s)) {
            assert!(states.contains_key(*state), "manca {state}");
        }
        let images = avatar_images(&dir, BUILTIN_ID).unwrap();
        assert!(images.states["idle"].starts_with("data:image/svg+xml;base64,"));
        assert_eq!(preview(&dir, BUILTIN_ID).unwrap(), images.states["idle"]);
    }

    #[test]
    fn il_formato_si_legge_e_si_riscrive_uguale() {
        let manifest = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(
            manifest.voice,
            Some(PackVoice {
                source: VoiceSource::App {
                    voice: VoiceRef {
                        engine: VoiceEngine::Windows,
                        id: "Elsa".into()
                    }
                },
                rate: Some(1.2)
            })
        );
        let again = parse(serde_json::to_string(&manifest).unwrap().as_bytes()).unwrap();
        assert_eq!(again, manifest);
        let piper = parse(
            br#"{"format":1,"name":"M","avatar":{"type":"images","states":{"idle":"a.png"}},
                "voice":{"type":"piper","model":"v.onnx","tokens":"tokens.txt"}}"#,
        )
        .unwrap();
        assert!(matches!(
            piper.voice.unwrap().source,
            VoiceSource::Piper { .. }
        ));
        assert!(
            parse(br#"{"format":2,"name":"x","avatar":{"type":"vrm","file":"a.vrm"}}"#).is_err()
        );
    }

    #[test]
    fn controlli_su_stati_percorsi_e_voce() {
        let dir = temp_dir("controlli");
        let check = |json: &str| {
            let pack = dir.join("p");
            let _ = std::fs::remove_dir_all(&pack);
            write_pack(&pack, json);
            read_manifest(&Source::Dir(pack)).map(|_| ())
        };
        assert!(check(SAMPLE).is_ok());
        let without_idle =
            r#"{"format":1,"name":"x","avatar":{"type":"images","states":{"happy":"felice.gif"}}}"#;
        assert!(check(without_idle).is_err());
        let unknown = r#"{"format":1,"name":"x","avatar":{"type":"images","states":{"idle":"fermo.png","volare":"fermo.png"}}}"#;
        assert!(check(unknown).is_err());
        for path in [
            "../fuori.png",
            "C:/Windows/a.png",
            "/etc/a.png",
            "a\\..\\b.png",
        ] {
            let json = format!(
                r#"{{"format":1,"name":"x","avatar":{{"type":"images","states":{{"idle":"{}"}}}}}}"#,
                path.replace('\\', "\\\\")
            );
            assert!(check(&json).is_err(), "{path}");
        }
        let script = r#"{"format":1,"name":"x","avatar":{"type":"images","states":{"idle":"companion.json"}}}"#;
        assert!(check(script).is_err());
        let missing_voice = r#"{"format":1,"name":"x","avatar":{"type":"images","states":{"idle":"fermo.png"}},
            "voice":{"type":"piper","model":"v.onnx","tokens":"tokens.txt"}}"#;
        assert!(check(missing_voice).is_err());
        let vrm = r#"{"format":1,"name":"x","avatar":{"type":"vrm","file":"a.vrm"}}"#;
        assert!(check(vrm).is_err());
    }

    #[test]
    fn importare_modificare_esportare_e_cancellare() {
        let root = temp_dir("ciclo");
        let dir = root.join(COMPANIONS_DIR);
        let source = root.join("sorgente");
        write_pack(&source, SAMPLE);

        let outcome = import(&dir, &source, false).unwrap();
        let installed = outcome.installed.unwrap();
        assert_eq!(installed.id, "neve");
        assert!(!installed.personality_reviewed);
        // Lo stesso nome: si chiede prima di sostituire.
        let again = import(&dir, &source, false).unwrap();
        assert_eq!(again.existing.as_deref(), Some("neve"));
        assert!(import(&dir, &source, true).unwrap().installed.is_some());

        // Il carattere visto dall'utente si ricorda per impronta.
        let mut reviewed = BTreeMap::new();
        reviewed.insert("neve".to_string(), personality_hash("Sei Neve."));
        assert!(list(&dir, &reviewed)[1].personality_reviewed);

        let image = root.join("nuova.webp");
        std::fs::write(&image, PNG).unwrap();
        let changed =
            set_image(&dir, "neve", &ImageSlot::State("sad".into()), Some(&image)).unwrap();
        let Avatar::Images { states, .. } = &changed.avatar else {
            panic!()
        };
        assert!(states["sad"].starts_with("state-sad-") && states["sad"].ends_with(".webp"));
        set_image(
            &dir,
            "neve",
            &ImageSlot::Emotion("arrabbiato".into()),
            Some(&image),
        )
        .unwrap();
        assert!(set_image(&dir, "neve", &ImageSlot::State("idle".into()), None).is_err());
        assert!(
            set_image(
                &dir,
                "neve",
                &ImageSlot::Emotion("no spazi".into()),
                Some(&image)
            )
            .is_err()
        );
        let removed = set_image(&dir, "neve", &ImageSlot::State("sad".into()), None).unwrap();
        let Avatar::Images { states, .. } = &removed.avatar else {
            panic!()
        };
        assert!(!states.contains_key("sad"));

        let text = CompanionText {
            name: "Neve 2".into(),
            description: String::new(),
            author: "io".into(),
            license: String::new(),
            personality: "Sei Neve, ma più allegra.".into(),
            profile: None,
        };
        assert_eq!(save_text(&dir, "neve", &text).unwrap().name, "Neve 2");
        assert!(save_text(&dir, BUILTIN_ID, &text).is_err());

        // Esportato e reimportato: lo stesso personaggio.
        let zip = root.join("neve.zip");
        export(&dir, "neve", &zip, &[]).unwrap();
        delete(&dir, "neve").unwrap();
        let back = import(&dir, &zip, false).unwrap().installed.unwrap();
        assert_eq!(back.manifest.unwrap().name, "Neve 2");

        // Anche Pino si esporta e si duplica.
        export(&dir, BUILTIN_ID, &root.join("pino.zip"), &[]).unwrap();
        let copy = duplicate(&dir, BUILTIN_ID, "(copia)").unwrap();
        assert_eq!(copy, "pino-copia");
        assert!(manifest(&dir, &copy).is_ok());
        assert!(delete(&dir, BUILTIN_ID).is_err());
        assert!(delete(&dir, "../fuori").is_err());
    }

    #[test]
    fn prompt_con_carattere_ed_emozioni() {
        let mut manifest = parse(SAMPLE.as_bytes()).unwrap();
        if let Avatar::Images { emotions, .. } = &mut manifest.avatar {
            emotions.insert("arrabbiato".into(), "felice.gif".into());
        }
        let prompt = system_prompt(&manifest, true, false, false);
        assert!(prompt.starts_with("Sei Neve."));
        assert!(prompt.contains("[felice], [triste], [sorpreso], [arrabbiato]"));
        assert!(prompt.contains("[saluta]"));
        // Indicare ha senso solo se vede lo schermo.
        assert!(!prompt.contains("[indica"));
        assert!(system_prompt(&manifest, true, false, true).contains("[indica:x,y]"));
        // Un carattere non ancora visto non si usa.
        let unseen = system_prompt(&manifest, false, true, true);
        assert!(unseen.starts_with("You are Neve,"));
        assert!(unseen.contains("[happy]"));
        assert!(unseen.contains("[wave]") && unseen.contains("[point:x,y]"));
    }

    #[test]
    fn personaggi_vrm_importati_modificati_ed_esportati() {
        use crate::vrm::tests::{VRM1, glb};
        let root = temp_dir("vrm");
        let dir = root.join(COMPANIONS_DIR);
        let model = root.join("Neve.vrm");
        std::fs::write(&model, glb(VRM1, b"xxxx\x89PNGfake")).unwrap();

        // Un .vrm da solo diventa un pacchetto, con nome e autore dal modello.
        let info = import(&dir, &model, false).unwrap().installed.unwrap();
        assert_eq!(info.id, "neve");
        let manifest = info.manifest.unwrap();
        assert_eq!(
            (manifest.name.as_str(), manifest.author.as_str()),
            ("Neve", "Io")
        );
        assert!(matches!(&manifest.avatar, Avatar::Vrm { file, .. } if file == VRM_FILE));
        assert!(is_vrm(&dir, "neve") && !is_vrm(&dir, BUILTIN_ID));
        assert_eq!(
            vrm_bytes(&dir, "neve").unwrap(),
            std::fs::read(&model).unwrap()
        );
        assert_eq!(vrm_info(&dir, "neve").unwrap().expressions.len(), 4);
        assert!(
            preview(&dir, "neve")
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert!(matches!(avatar(&dir, "neve").unwrap(), AvatarData::Vrm(_)));
        assert!(matches!(
            avatar(&dir, BUILTIN_ID).unwrap(),
            AvatarData::Images(_)
        ));

        // Emozioni legate alle espressioni, anche nel prompt.
        set_vrm_emotion(&dir, "neve", "arrabbiata", Some("arrabbiata")).unwrap();
        let changed = set_vrm_emotion(&dir, "neve", "surprised", Some("aa")).unwrap();
        assert_eq!(
            emotion_tags(&changed, false),
            vec!["felice", "triste", "sorpreso", "arrabbiata"]
        );
        assert!(set_vrm_emotion(&dir, "neve", "no spazi", Some("aa")).is_err());
        assert!(set_vrm_emotion(&dir, "neve", "x", Some("a\nb")).is_err());
        let removed = set_vrm_emotion(&dir, "neve", "surprised", None).unwrap();
        let Avatar::Vrm { emotions, .. } = &removed.avatar else {
            panic!()
        };
        assert_eq!(emotions.keys().collect::<Vec<_>>(), vec!["arrabbiata"]);

        // Un altro modello al posto del primo; un file che non è VRM no.
        let replaced = set_vrm(&dir, "neve", &model).unwrap();
        let Avatar::Vrm { file, .. } = &replaced.avatar else {
            panic!()
        };
        assert!(file.starts_with("model-") && !dir.join("neve").join(VRM_FILE).exists());
        let fake = root.join("finto.vrm");
        std::fs::write(&fake, b"niente").unwrap();
        assert!(set_vrm(&dir, "neve", &fake).is_err());
        assert!(import(&dir, &fake, false).is_err());

        // Esportato e reimportato con lo zip.
        let zip = root.join("neve.zip");
        export(&dir, "neve", &zip, &[]).unwrap();
        delete(&dir, "neve").unwrap();
        let back = import(&dir, &zip, false).unwrap().installed.unwrap();
        assert!(matches!(back.manifest.unwrap().avatar, Avatar::Vrm { .. }));
        // Uno zip con un "VRM" rotto non entra.
        let pack = root.join("rotto");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("a.vrm"), b"rotto").unwrap();
        std::fs::write(
            pack.join(MANIFEST),
            r#"{"format":1,"name":"Rotto","avatar":{"type":"vrm","file":"a.vrm"}}"#,
        )
        .unwrap();
        assert!(import(&dir, &pack, false).is_err());
    }

    #[test]
    fn metadati_di_sherpa_nel_modello() {
        let dir = temp_dir("metadati");
        let good = dir.join("buono.onnx");
        let mut bytes = vec![0u8; (1 << 20) - 4];
        bytes.extend_from_slice(b"sample_rate 22050");
        std::fs::write(&good, &bytes).unwrap();
        assert!(has_sherpa_metadata(&good));
        let bad = dir.join("piper.onnx");
        std::fs::write(&bad, vec![1u8; 3000]).unwrap();
        assert!(!has_sherpa_metadata(&bad));
        assert!(!has_sherpa_metadata(&dir.join("assente.onnx")));
    }

    #[test]
    fn identificatori_dal_nome() {
        let dir = temp_dir("id");
        assert_eq!(new_id(&dir, "Hatsune Miku!"), "hatsune-miku");
        assert_eq!(new_id(&dir, "Però è già"), "pero-e-gia");
        assert_eq!(new_id(&dir, "Pino"), "pino-2");
        assert_eq!(new_id(&dir, "???"), "companion");
        std::fs::create_dir_all(dir.join("neve")).unwrap();
        assert_eq!(new_id(&dir, "Neve"), "neve-2");
    }
}
