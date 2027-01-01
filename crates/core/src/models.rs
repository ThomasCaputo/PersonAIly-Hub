//! Libreria dei modelli locali: cerca i file `.gguf` nelle cartelle scelte dall'utente.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::gguf;

/// Profondità massima di ricerca nelle sottocartelle.
const MAX_DEPTH: usize = 6;

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub path: String,
    pub file_name: String,
    /// Nome leggibile: quello scritto nel file, altrimenti il nome del file.
    pub name: String,
    pub size_bytes: u64,
    pub architecture: Option<String>,
    pub size_label: Option<String>,
    pub quantization: Option<String>,
    pub context_length: Option<u64>,
    pub block_count: Option<u64>,
    pub embedding_length: Option<u64>,
    pub head_count: Option<u64>,
    pub head_count_kv: Option<u64>,
    /// Componente visivo (`mmproj-….gguf`) nella stessa cartella: con questo
    /// il modello può leggere le immagini.
    pub mmproj: Option<String>,
    pub mmproj_bytes: Option<u64>,
    /// Testa di previsione di più token nella stessa cartella (ADR 0037).
    pub mtp: Option<String>,
    pub mtp_bytes: Option<u64>,
    /// Adattatori LoRA della stessa architettura nella stessa cartella.
    pub loras: Vec<SupportFile>,
    /// Modelli che possono fargli da bozza (stesso vocabolario, più piccoli);
    /// li conosce solo l'elenco completo dei modelli.
    pub draft_candidates: Vec<String>,
    /// Tipo di vocabolario e numero di token, per i modelli bozza.
    pub tokenizer_model: Option<String>,
    pub vocab_size: Option<u64>,
    /// In quanti file è diviso il modello (`-00001-of-00003.gguf`); 1 se è
    /// in un file solo. `path` è sempre la prima parte.
    pub parts: u32,
    /// Presente se il file non si è potuto leggere.
    pub error: Option<String>,
    /// Se e come si controlla il ragionamento ("thinking") del modello: con
    /// `switch` si accende e spegne, con `effort` (gpt-oss) si riduce.
    pub thinking: gguf::ThinkingControl,
    /// Se il contesto si può estendere con YaRN (ADR 0030).
    pub context_extension: gguf::ContextExtension,
    /// Il contesto massimo con YaRN acceso; `None` se non si può estendere.
    pub extended_context_length: Option<u64>,
    /// Limiti del template di chat, per adattare la conversazione.
    #[serde(skip)]
    #[ts(skip)]
    pub template: gguf::TemplateLimits,
    /// Dettagli per la stima della memoria: non servono all'interfaccia.
    #[serde(skip)]
    #[ts(skip)]
    pub layout: gguf::Layout,
}

impl ModelInfo {
    /// Il contesto nativo, se il modello si può estendere con YaRN.
    pub fn yarn_native_context(&self) -> Option<u64> {
        self.context_length
            .filter(|_| self.context_extension == gguf::ContextExtension::Available)
    }
}

/// Lunghezza del suffisso `-00001-of-00003.gguf` dei modelli divisi.
const SPLIT_SUFFIX_LEN: usize = 20;

/// Un modello diviso in più file: `nome-00001-of-00003.gguf`.
/// Restituisce la parte (da 1) e il totale.
pub fn split_part(file_name: &str) -> Option<(u32, u32)> {
    if file_name.len() < SPLIT_SUFFIX_LEN
        || !file_name.is_char_boundary(file_name.len() - SPLIT_SUFFIX_LEN)
    {
        return None;
    }
    let suffix = &file_name[file_name.len() - SPLIT_SUFFIX_LEN..];
    if !suffix.is_ascii()
        || !suffix.starts_with('-')
        || !suffix[6..10].eq_ignore_ascii_case("-of-")
        || !suffix[15..20].eq_ignore_ascii_case(".gguf")
    {
        return None;
    }
    let part_str = &suffix[1..6];
    let total_str = &suffix[10..15];
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(part_str) || !digits(total_str) {
        return None;
    }
    let (part, total): (u32, u32) = (part_str.parse().ok()?, total_str.parse().ok()?);
    (part >= 1 && part <= total).then_some((part, total))
}

/// I file di tutte le parti di un modello diviso, a partire dalla prima.
/// Per un modello in un file solo, il file stesso.
pub fn split_files(first: &Path) -> Vec<PathBuf> {
    let name = first
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some((1, total)) = split_part(&name) else {
        return vec![first.to_path_buf()];
    };
    let base = &name[..name.len() - SPLIT_SUFFIX_LEN];
    let suffix = &name[name.len() - SPLIT_SUFFIX_LEN..];
    let sep = &suffix[6..10];
    let ext = &suffix[15..20];
    (1..=total)
        .map(|part| first.with_file_name(format!("{base}-{part:05}{sep}{total:05}{ext}")))
        .collect()
}

/// `true` per il componente visivo di un modello: `mmproj-….gguf`,
/// `…-mmproj-….gguf`, `….mmproj-Q8_0.gguf` (come li chiama mradermacher).
pub fn is_mmproj(file_name: &str) -> bool {
    let name = file_name.to_lowercase();
    name.ends_with(".gguf")
        && (name.starts_with("mmproj") || name.contains("-mmproj") || name.contains(".mmproj"))
}

/// Che cosa fa un file di supporto (ADR 0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum SupportKind {
    /// Componente visivo (`mmproj`, architettura `clip`): legge le immagini.
    Vision,
    /// Testa di previsione di più token (`gemma4-assistant`): propone token
    /// in anticipo che il modello controlla, quindi genera più in fretta.
    Mtp,
    /// Adattatore LoRA (`general.type = adapter`).
    Lora,
}

/// Un file che accompagna un modello senza esserlo.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SupportFile {
    pub path: String,
    pub file_name: String,
    pub kind: SupportKind,
    pub size_bytes: u64,
    /// L'architettura del modello a cui si abbina (`gemma4` per una testa
    /// `gemma4-assistant`, quella dichiarata da un LoRA); `None` = qualunque.
    #[serde(skip)]
    #[ts(skip)]
    base_architecture: Option<String>,
    /// La larghezza del modello a cui si abbina (`embedding_length_out`).
    #[serde(skip)]
    #[ts(skip)]
    width: Option<u64>,
}

/// Il ruolo di un file `.gguf`, dai metadati.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Model,
    Support(SupportKind),
    /// Utile solo a chi quantizza (`imatrix`), o illeggibile con il nome di
    /// un componente visivo.
    Ignored,
}

fn role(brief: Option<&gguf::Brief>, file_name: &str) -> Role {
    let Some(brief) = brief else {
        return if is_mmproj(file_name) {
            Role::Ignored
        } else {
            Role::Model
        };
    };
    let arch = brief.architecture.as_deref().unwrap_or_default();
    match brief.general_type.as_deref() {
        _ if arch == "clip" => Role::Support(SupportKind::Vision),
        Some("mmproj") => Role::Support(SupportKind::Vision),
        _ if arch.ends_with("-assistant") => Role::Support(SupportKind::Mtp),
        Some("adapter") => Role::Support(SupportKind::Lora),
        Some("imatrix") => Role::Ignored,
        _ => Role::Model,
    }
}

fn support_file(path: &Path, brief: &gguf::Brief, kind: SupportKind) -> SupportFile {
    let arch = brief.architecture.clone();
    SupportFile {
        path: path.to_string_lossy().into_owned(),
        file_name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        kind,
        size_bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        base_architecture: match kind {
            SupportKind::Vision => None,
            SupportKind::Mtp => arch.map(|a| a.trim_end_matches("-assistant").to_string()),
            SupportKind::Lora => arch,
        },
        width: match kind {
            SupportKind::Mtp => brief.embedding_length_out,
            _ => None,
        },
    }
}

/// I file di supporto in una cartella (non nelle sottocartelle).
fn supports_in(dir: &Path) -> Vec<SupportFile> {
    let mut found: Vec<SupportFile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_model_file(p))
        .filter_map(|p| {
            let brief = gguf::read_brief(&p).ok()?;
            let name = p.file_name()?.to_string_lossy().into_owned();
            match role(Some(&brief), &name) {
                Role::Support(kind) => Some(support_file(&p, &brief, kind)),
                _ => None,
            }
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Quanto il nome di un file di supporto somiglia a quello del modello: le
/// lettere iniziali in comune, dopo aver tolto `mmproj-`/`mtp-` davanti
/// (`mmproj-Qwen2.5-VL-7B-f16.gguf` per `Qwen2.5-VL-7B-Q4_K_M.gguf`).
fn name_score(support: &str, model: &str) -> usize {
    let support = support.to_lowercase();
    let model = model.to_lowercase();
    let support = support
        .trim_start_matches("mmproj")
        .trim_start_matches("mtp")
        .trim_start_matches(['-', '_']);
    support
        .chars()
        .zip(model.chars())
        .take_while(|(a, b)| a == b)
        .count()
}

/// I file di supporto che vanno con un modello: della sua cartella, della
/// sua architettura (per MTP e LoRA) e della sua larghezza (per MTP). Tra più
/// componenti visivi o teste MTP vince il nome più simile, a parità il primo
/// in ordine alfabetico.
fn matching<'a>(
    model_path: &Path,
    architecture: Option<&str>,
    width: Option<u64>,
    supports: &'a [SupportFile],
) -> (
    Option<&'a SupportFile>,
    Option<&'a SupportFile>,
    Vec<&'a SupportFile>,
) {
    let dir = model_path.parent();
    let model_name = model_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fits = |s: &&SupportFile| {
        Path::new(&s.path).parent() == dir
            && s.base_architecture
                .as_deref()
                .is_none_or(|a| Some(a) == architecture)
            && s.width.is_none_or(|w| width.is_none_or(|m| m == w))
    };
    let best = |kind: SupportKind| {
        let candidates: Vec<&SupportFile> = supports
            .iter()
            .filter(|s| s.kind == kind)
            .filter(fits)
            .collect();
        let top = candidates
            .iter()
            .map(|s| name_score(&s.file_name, &model_name))
            .max()?;
        candidates
            .into_iter()
            .find(|s| name_score(&s.file_name, &model_name) == top)
    };
    let loras = supports
        .iter()
        .filter(|s| s.kind == SupportKind::Lora)
        .filter(fits)
        .collect();
    (best(SupportKind::Vision), best(SupportKind::Mtp), loras)
}

/// Il componente visivo adatto a un modello, cercato nella sua cartella.
pub fn find_mmproj(model: &Path) -> Option<PathBuf> {
    let supports = supports_in(model.parent()?);
    let (vision, _, _) = matching(model, None, None, &supports);
    vision.map(|s| PathBuf::from(&s.path))
}

/// Un modello bozza va bene per `model` se ha lo stesso vocabolario (stesso
/// tipo e, come vuole llama.cpp, al massimo 128 token di differenza) ed è
/// più piccolo (ADR 0037).
pub fn draft_compatible(model: &ModelInfo, draft: &ModelInfo) -> bool {
    model.path != draft.path
        && draft.error.is_none()
        && draft.size_bytes < model.size_bytes
        && model.tokenizer_model.is_some()
        && model.tokenizer_model == draft.tokenizer_model
        && matches!(
            (model.vocab_size, draft.vocab_size),
            (Some(a), Some(b)) if a.abs_diff(b) <= 128
        )
}

/// Legge le informazioni di un modello. Per un modello diviso `path` è la
/// prima parte, e la dimensione è quella di tutte le parti.
pub fn inspect(path: &Path) -> ModelInfo {
    let supports = path.parent().map(supports_in).unwrap_or_default();
    inspect_with(path, &supports)
}

/// Come [`inspect`], con i file di supporto della cartella già letti.
fn inspect_with(path: &Path, supports: &[SupportFile]) -> ModelInfo {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let files = split_files(path);
    let parts = files.len() as u32;
    let missing = files.iter().filter(|f| !f.is_file()).count();
    let size_bytes = files
        .iter()
        .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
        .sum();
    let (mut meta, mut error) = match gguf::read_meta(path) {
        Ok(meta) => (meta, None),
        Err(e) => (gguf::GgufMeta::default(), Some(e.to_string())),
    };
    if missing > 0 && error.is_none() {
        error = Some(format!(
            "il modello è diviso in {parts} file e ne mancano {missing}"
        ));
    }
    // In un modello diviso i tensori sono sparsi tra le parti: la stima
    // della memoria li vuole tutti. Se una parte non si legge resta quella
    // fatta con la prima, più prudente.
    if parts > 1 && error.is_none() {
        let all: Result<Vec<Vec<(String, u64)>>, _> =
            files.iter().map(|f| gguf::read_tensor_list(f)).collect();
        if let Ok(all) = all {
            meta.layout.set_tensors(&all.concat());
        }
    }
    let (vision, mtp, loras) = matching(
        path,
        meta.architecture.as_deref(),
        meta.embedding_length,
        supports,
    );
    // Nel nome di un modello diviso il numero della parte non serve.
    let display_stem = match split_part(&file_name) {
        Some(_) => file_name[..file_name.len() - SPLIT_SUFFIX_LEN].to_string(),
        None => file_name.trim_end_matches(".gguf").to_string(),
    };

    // Il nome del file è più preciso del campo `general.file_type`: con le
    // quantizzazioni miste (le "UD" di Unsloth) quel campo dice spesso il
    // tipo sbagliato, per esempio Q8_0 per un file UD-Q6_K_XL.
    let quantization = quantization_from_name(&display_stem).or(meta.quantization);

    ModelInfo {
        path: path.to_string_lossy().into_owned(),
        name: meta
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(display_stem),
        file_name,
        size_bytes,
        architecture: meta.architecture,
        size_label: meta.size_label,
        quantization,
        context_length: meta.context_length,
        block_count: meta.block_count,
        embedding_length: meta.embedding_length,
        head_count: meta.head_count,
        head_count_kv: meta.head_count_kv,
        mmproj: vision.map(|s| s.path.clone()),
        mmproj_bytes: vision.map(|s| s.size_bytes),
        mtp: mtp.map(|s| s.path.clone()),
        mtp_bytes: mtp.map(|s| s.size_bytes),
        loras: loras.into_iter().cloned().collect(),
        draft_candidates: Vec::new(),
        tokenizer_model: meta.tokenizer_model,
        vocab_size: meta.vocab_size,
        parts,
        error,
        thinking: meta.thinking,
        context_extension: meta.context_extension,
        extended_context_length: crate::local::extended_context(
            meta.context_length,
            meta.context_extension,
        ),
        template: meta.template,
        layout: meta.layout,
    }
}

/// La quantizzazione scritta nel nome del file (`…-Q4_K_M`, `…-UD-Q6_K_XL`,
/// `….IQ3_XXS`, `…-BF16`), se c'è.
pub fn quantization_from_name(stem: &str) -> Option<String> {
    let upper = stem.to_ascii_uppercase();
    let tokens: Vec<&str> = upper.split(['-', '.']).collect();
    let is_quant = |t: &str| {
        if matches!(t, "F16" | "F32" | "BF16" | "MXFP4") {
            return true;
        }
        let mut parts = t.split('_');
        let head = parts.next().unwrap_or("");
        let base = head.strip_prefix('I').unwrap_or(head);
        let Some(digits) = base.strip_prefix('Q') else {
            return false;
        };
        !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit())
            && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()))
    };
    let i = tokens.iter().rposition(|t| is_quant(t))?;
    let quant = tokens[i];
    Some(match i.checked_sub(1).map(|j| tokens[j]) {
        Some("UD") => format!("UD-{quant}"),
        _ => quant.to_string(),
    })
}

/// I modelli delle cartelle e i file di supporto che non vanno con nessuno.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub models: Vec<ModelInfo>,
    pub orphans: Vec<SupportFile>,
}

/// Cerca tutti i modelli nelle cartelle indicate, in ordine alfabetico.
pub fn scan(folders: &[PathBuf]) -> Vec<ModelInfo> {
    scan_library(folders).models
}

/// Cerca modelli e file di supporto nelle cartelle indicate. Ogni file si
/// classifica dai metadati (ADR 0037): i file di supporto non sono modelli,
/// ma vanno con i modelli della loro cartella.
pub fn scan_library(folders: &[PathBuf]) -> Library {
    let mut files = Vec::new();
    for folder in folders {
        collect(folder, 0, &mut files);
    }
    files.sort();
    files.dedup();

    let mut model_paths = Vec::new();
    let mut supports = Vec::new();
    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let brief = gguf::read_brief(path).ok();
        match role(brief.as_ref(), &name) {
            Role::Model => model_paths.push(path),
            Role::Support(kind) => {
                if let Some(brief) = &brief {
                    supports.push(support_file(path, brief, kind));
                }
            }
            Role::Ignored => {}
        }
    }

    let mut models: Vec<ModelInfo> = model_paths
        .iter()
        .map(|p| inspect_with(p, &supports))
        .collect();
    // I modelli bozza: lo stesso vocabolario, più piccoli.
    let candidates: Vec<Vec<String>> = models
        .iter()
        .map(|m| {
            models
                .iter()
                .filter(|d| draft_compatible(m, d))
                .map(|d| d.path.clone())
                .collect()
        })
        .collect();
    for (model, list) in models.iter_mut().zip(candidates) {
        model.draft_candidates = list;
    }
    let used = |s: &SupportFile| {
        models.iter().any(|m| {
            m.mmproj.as_deref() == Some(&s.path)
                || m.mtp.as_deref() == Some(&s.path)
                || m.loras.iter().any(|l| l.path == s.path)
        })
    };
    let orphans = supports.iter().filter(|s| !used(s)).cloned().collect();
    models.sort_by_key(|m| m.name.to_lowercase());
    Library { models, orphans }
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_DEPTH {
                collect(&path, depth + 1, out);
            }
        } else if is_model_file(&path) {
            out.push(path);
        }
    }
}

fn is_model_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // Di un modello diviso in più file si elenca solo la prima parte. Se è
    // un modello o un file di supporto lo dicono poi i metadati.
    name.ends_with(".gguf") && split_part(&name).is_none_or(|(part, _)| part == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scrive un GGUF con architettura, `general.type` e interi dati.
    fn write(path: &Path, arch: &str, general_type: Option<&str>, ints: &[(&str, u32)]) {
        let mut texts = vec![("general.architecture", arch)];
        if let Some(t) = general_type {
            texts.push(("general.type", t));
        }
        std::fs::write(path, gguf::tests::gguf_kv(&texts, ints)).unwrap();
    }

    #[test]
    fn trova_i_modelli_nelle_sottocartelle() {
        let root = std::env::temp_dir().join(format!("models-test-{}", std::process::id()));
        let sub = root.join("autore").join("modello");
        std::fs::create_dir_all(&sub).unwrap();
        gguf::tests::write_sample(&sub.join("prova.gguf"));
        write(&sub.join("mmproj-prova.gguf"), "clip", None, &[]);
        std::fs::write(root.join("note.txt"), "non un modello").unwrap();

        let models = scan(std::slice::from_ref(&root));
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(models.len(), 1);
        assert_eq!(models[0].file_name, "prova.gguf");
        assert_eq!(models[0].name, "Modello di prova");
        assert_eq!(models[0].error, None);
        assert!(
            models[0]
                .mmproj
                .as_deref()
                .unwrap()
                .ends_with("mmproj-prova.gguf")
        );
    }

    #[test]
    fn legge_la_quantizzazione_dal_nome() {
        let q = |s: &str| quantization_from_name(s);
        assert_eq!(
            q("NVIDIA-Nemotron-3.5-Bolt-E4B-UD-Q6_K_XL").as_deref(),
            Some("UD-Q6_K_XL")
        );
        assert_eq!(q("Qwen2.5-7B-Instruct-Q4_K_M").as_deref(), Some("Q4_K_M"));
        assert_eq!(q("gemma-3-1b-it-UD-Q4_K_XL").as_deref(), Some("UD-Q4_K_XL"));
        assert_eq!(q("Llama-3.1-8B.IQ3_XXS").as_deref(), Some("IQ3_XXS"));
        assert_eq!(q("phi-4-bf16").as_deref(), Some("BF16"));
        assert_eq!(q("qwen2.5-coder-7b-instruct-q8_0").as_deref(), Some("Q8_0"));
        assert_eq!(q("Qwen2.5-7B-Instruct"), None);
        assert_eq!(q("modello"), None);
    }

    #[test]
    fn riconosce_i_modelli_divisi() {
        assert_eq!(
            split_part("Grande-Q4_K_M-00001-of-00003.gguf"),
            Some((1, 3))
        );
        assert_eq!(split_part("grande-00003-of-00003.gguf"), Some((3, 3)));
        assert_eq!(split_part("grande-00004-of-00003.gguf"), None);
        assert_eq!(split_part("modello-Q4_K_M.gguf"), None);
        assert_eq!(split_part("v-1-of-2.gguf"), None);
        let files = split_files(Path::new("c/Grande-00001-of-00002.gguf"));
        assert_eq!(
            files,
            [
                PathBuf::from("c/Grande-00001-of-00002.gguf"),
                PathBuf::from("c/Grande-00002-of-00002.gguf")
            ]
        );
        assert!(!is_model_file(Path::new("c/Grande-00002-of-00002.gguf")));
        assert!(is_model_file(Path::new("c/Grande-00001-of-00002.gguf")));
    }

    #[test]
    fn un_modello_diviso_si_misura_su_tutte_le_parti() {
        let dir = std::env::temp_dir().join(format!("models-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("Grande-00001-of-00002.gguf");
        std::fs::write(
            &first,
            gguf::tests::gguf_with_tensors(&[("token_embd.weight", 640)]),
        )
        .unwrap();
        std::fs::write(
            dir.join("Grande-00002-of-00002.gguf"),
            gguf::tests::gguf_with_tensors(&[("output.weight", 640)]),
        )
        .unwrap();
        let model = inspect(&first);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(model.parts, 2);
        assert_eq!(model.layout.token_embd_bytes, 640);
        // `output.weight` sta nella seconda parte: il modello non riusa gli
        // embedding in uscita, quindi niente copia in più sulla GPU.
        assert!(!model.layout.tied_output);
    }

    #[test]
    fn sceglie_il_componente_visivo_piu_simile() {
        let root = std::env::temp_dir().join(format!("mmproj-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in [
            "mmproj-gemma-3-4b-f16.gguf",
            "mmproj-qwen2.5-vl-7b-f16.gguf",
        ] {
            write(&root.join(name), "clip", None, &[]);
        }
        write(
            &root.join("Qwen2.5-VL-7B-Q4_K_M.gguf"),
            "qwen2vl",
            None,
            &[],
        );
        let found = find_mmproj(&root.join("Qwen2.5-VL-7B-Q4_K_M.gguf"));
        let _ = std::fs::remove_dir_all(&root);
        assert!(found.unwrap().ends_with("mmproj-qwen2.5-vl-7b-f16.gguf"));
    }

    #[test]
    fn riconosce_il_componente_visivo_coi_nomi_di_mradermacher() {
        assert!(is_mmproj("Firefly-v5.mmproj-Q8_0.gguf"));
        assert!(is_mmproj("mmproj-Q8_0.gguf"));
        assert!(!is_mmproj("Firefly-v5.Q6_K.gguf"));

        let root = std::env::temp_dir().join(format!("mmproj-mrad-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        write(&root.join("Firefly-v5.mmproj-Q8_0.gguf"), "clip", None, &[]);
        write(&root.join("Firefly-v5.Q6_K.gguf"), "gemma4", None, &[]);
        let found = find_mmproj(&root.join("Firefly-v5.Q6_K.gguf"));
        let _ = std::fs::remove_dir_all(&root);
        assert!(found.unwrap().ends_with("Firefly-v5.mmproj-Q8_0.gguf"));
    }

    #[test]
    fn i_file_di_supporto_si_riconoscono_dai_metadati() {
        let brief = |arch: &str, t: Option<&str>| gguf::Brief {
            architecture: Some(arch.into()),
            general_type: t.map(str::to_string),
            ..Default::default()
        };
        let r = |b: gguf::Brief| role(Some(&b), "x.gguf");
        assert_eq!(r(brief("clip", None)), Role::Support(SupportKind::Vision));
        assert_eq!(
            r(brief("clip", Some("mmproj"))),
            Role::Support(SupportKind::Vision)
        );
        assert_eq!(
            r(brief("gemma4-assistant", None)),
            Role::Support(SupportKind::Mtp)
        );
        assert_eq!(
            r(brief("llama", Some("adapter"))),
            Role::Support(SupportKind::Lora)
        );
        assert_eq!(r(brief("llama", Some("imatrix"))), Role::Ignored);
        assert_eq!(r(brief("gemma4", Some("model"))), Role::Model);
        assert_eq!(r(brief("nomic-bert-moe", None)), Role::Model);
        // Illeggibile: col nome di un componente visivo non è un modello.
        assert_eq!(role(None, "mmproj-x.gguf"), Role::Ignored);
        assert_eq!(role(None, "rotto.gguf"), Role::Model);
    }

    #[test]
    fn abbina_testa_mtp_e_lora_al_loro_modello() {
        // Come la cartella di Gemma4-12B-QAT: modello, testa MTP, visione;
        // in più un LoRA giusto, uno di un'altra architettura e una testa MTP
        // per un modello più largo.
        let root = std::env::temp_dir().join(format!("supporti-{}", std::process::id()));
        let dir = root.join("gemma");
        std::fs::create_dir_all(&dir).unwrap();
        let width = [("gemma4.embedding_length", 3840)];
        write(&dir.join("Gemma4-12B-Q4_K_M.gguf"), "gemma4", None, &width);
        write(&dir.join("mmproj-Gemma4-12B-BF16.gguf"), "clip", None, &[]);
        write(
            &dir.join("mtp-gemma-4-12B-it.gguf"),
            "gemma4-assistant",
            None,
            &[("gemma4-assistant.embedding_length_out", 3840)],
        );
        write(
            &dir.join("mtp-gemma-4-27B-it.gguf"),
            "gemma4-assistant",
            None,
            &[("gemma4-assistant.embedding_length_out", 5376)],
        );
        write(&dir.join("stile.gguf"), "gemma4", Some("adapter"), &[]);
        write(&dir.join("altro.gguf"), "llama", Some("adapter"), &[]);
        write(&dir.join("imatrix.gguf"), "gemma4", Some("imatrix"), &[]);

        let library = scan_library(std::slice::from_ref(&root));
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(library.models.len(), 1);
        let model = &library.models[0];
        assert!(
            model
                .mmproj
                .as_deref()
                .unwrap()
                .ends_with("mmproj-Gemma4-12B-BF16.gguf")
        );
        assert!(
            model
                .mtp
                .as_deref()
                .unwrap()
                .ends_with("mtp-gemma-4-12B-it.gguf")
        );
        let loras: Vec<&str> = model.loras.iter().map(|l| l.file_name.as_str()).collect();
        assert_eq!(loras, ["stile.gguf"]);
        // Senza modello: la testa del 27B e il LoRA per llama. L'imatrix no.
        let mut orphans: Vec<&str> = library
            .orphans
            .iter()
            .map(|o| o.file_name.as_str())
            .collect();
        orphans.sort();
        assert_eq!(orphans, ["altro.gguf", "mtp-gemma-4-27B-it.gguf"]);
    }

    #[test]
    fn modelli_bozza_con_lo_stesso_vocabolario() {
        let info = |path: &str, size: u64, tokenizer: &str, vocab: u64| ModelInfo {
            path: path.into(),
            size_bytes: size,
            tokenizer_model: Some(tokenizer.into()),
            vocab_size: Some(vocab),
            ..inspect(Path::new("non-esiste.gguf"))
        };
        let mut big = info("7b.gguf", 4_000, "gpt2", 152_064);
        big.error = None;
        let mut small = info("0.5b.gguf", 400, "gpt2", 151_936);
        small.error = None;
        let mut other = info("llama.gguf", 400, "llama", 152_064);
        other.error = None;
        // Qwen2.5 0.5B per il 7B: 128 token di differenza al massimo.
        assert!(draft_compatible(&big, &small));
        assert!(!draft_compatible(&small, &big));
        assert!(!draft_compatible(&big, &big));
        assert!(!draft_compatible(&big, &other));
    }
}
