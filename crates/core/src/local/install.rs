//! Download e installazione di llama.cpp nella cartella dati dell'app.
//!
//! I file vengono presi dalla release ufficiale indicata da
//! [`LLAMA_CPP_BUILD`](super::LLAMA_CPP_BUILD) e controllati con la loro
//! impronta SHA-256, scritta qui nel codice: un file alterato o incompleto
//! viene rifiutato prima di essere estratto.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::LLAMA_CPP_BUILD;
use crate::error::{Error, Result};

pub(crate) const RELEASE_URL: &str = "https://github.com/ggml-org/llama.cpp/releases/download";

/// Un archivio da scaricare.
pub struct EngineFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// Un archivio di cui si conoscono nome, dimensione e impronta SHA-256: le
/// build fisse, con l'impronta scritta nel codice, e quelle più recenti di
/// llama.cpp, con l'impronta data da GitHub (ADR 0038).
pub(crate) trait Archive {
    fn name(&self) -> &str;
    fn size(&self) -> u64;
    fn sha256(&self) -> &str;
}

impl Archive for EngineFile {
    fn name(&self) -> &str {
        self.name
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn sha256(&self) -> &str {
        self.sha256
    }
}

/// Versione di llama.cpp adatta all'hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    /// GPU NVIDIA.
    Cuda,
    /// Altre GPU (AMD, Intel).
    Vulkan,
    /// Solo processore.
    Cpu,
}

impl Variant {
    /// Tutte le varianti, nell'ordine in cui si propongono.
    pub const ALL: [Variant; 3] = [Variant::Cuda, Variant::Vulkan, Variant::Cpu];

    pub fn id(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Vulkan => "vulkan",
            Self::Cpu => "cpu",
        }
    }

    /// La variante di una cartella di installazione (`b12110-cuda`).
    pub fn from_dir_name(name: &str) -> Option<Variant> {
        let (_, id) = name.rsplit_once('-')?;
        Self::ALL.into_iter().find(|v| v.id() == id)
    }

    /// Archivi che compongono questa variante (Windows x64 e Linux x64).
    pub fn files(self) -> &'static [EngineFile] {
        #[cfg(target_os = "linux")]
        {
            match self {
                Self::Cuda => &[
                    EngineFile {
                        name: "llama-b12110-bin-ubuntu-cuda-13.4-x64.tar.gz",
                        size: 168_275_993,
                        sha256: "2afd2ca540da119570b1dac36b5a2c862bb03a3b789c46661dfa55e600f5b19b",
                    },
                    // Librerie CUDA di NVIDIA, necessarie per usare la GPU.
                    EngineFile {
                        name: "cudart-llama-b12110-bin-ubuntu-cuda-13.4-x64.tar.gz",
                        size: 440_232_657,
                        sha256: "9b1110161943882ec85c8e9ae641075ee8c962a50f8f1e36534ee65ea1e56ed9",
                    },
                ],
                Self::Vulkan => &[EngineFile {
                    name: "llama-b12110-bin-ubuntu-vulkan-x64.tar.gz",
                    size: 35_858_360,
                    sha256: "a5d741940956ec62e8783aee7e5a4c7c761af867d6f027c3277a51e1a3ac59b0",
                }],
                Self::Cpu => &[EngineFile {
                    name: "llama-b12110-bin-ubuntu-x64.tar.gz",
                    size: 23_051_958,
                    sha256: "368227edcc229be5f9bed16a2223d79b5e41d0ac2e19bcf5825e82291c060e55",
                }],
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            match self {
                Self::Cuda => &[
                    EngineFile {
                        name: "llama-b12110-bin-win-cuda-13.4-x64.zip",
                        size: 169_175_655,
                        sha256: "dc910a969190b5d42e189afd73117f6bbdd8dd8ed6586342c5e0b82cab62c673",
                    },
                    // Librerie CUDA di NVIDIA, necessarie per usare la GPU.
                    EngineFile {
                        name: "cudart-llama-bin-win-cuda-13.4-x64.zip",
                        size: 423_535_356,
                        sha256: "738f8c251ac22b70c3ae6f83a10cf222725df0395246a2cf58f32bdb85fbe668",
                    },
                ],
                Self::Vulkan => &[EngineFile {
                    name: "llama-b12110-bin-win-vulkan-x64.zip",
                    size: 37_661_146,
                    sha256: "9732a5e48887ca54d0bfe4af4324dc85fd56cd8cda19b52df3542fa6ebe6874f",
                }],
                Self::Cpu => &[EngineFile {
                    name: "llama-b12110-bin-win-cpu-x64.zip",
                    size: 24_708_445,
                    sha256: "98901e327c252875accaf2d1bf364e10e868843b0b63468baad1aa945cdc5da2",
                }],
            }
        }
    }

    pub fn download_bytes(self) -> u64 {
        self.files().iter().map(|f| f.size).sum()
    }

    /// Nome della cartella in cui la variante viene installata.
    pub fn dir_name(self) -> String {
        format!("{LLAMA_CPP_BUILD}-{}", self.id())
    }
}

/// Fase dell'installazione, per la barra di avanzamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Download,
    Extract,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Scarica, controlla ed estrae una variante di llama.cpp in `bin_dir`.
/// Restituisce la cartella di installazione.
pub async fn install(
    http: &reqwest::Client,
    bin_dir: &Path,
    variant: Variant,
    on_progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    let base = format!("{RELEASE_URL}/{LLAMA_CPP_BUILD}");
    install_archives(
        http,
        bin_dir,
        &variant.dir_name(),
        &base,
        variant.files(),
        on_progress,
    )
    .await
}

/// Scarica da `base_url` gli archivi `files`, ne controlla dimensione e
/// impronta e li estrae in `bin_dir/dir_name`, che sostituisce solo a
/// estrazione completata. Serve sia a llama.cpp sia a whisper.cpp (ADR 0031).
pub(crate) async fn install_archives<F: Archive>(
    http: &reqwest::Client,
    bin_dir: &Path,
    dir_name: &str,
    base_url: &str,
    files: &[F],
    mut on_progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    let download_dir = bin_dir.join("_download");
    let staging_dir = bin_dir.join(format!("{dir_name}.tmp"));
    let final_dir = bin_dir.join(dir_name);

    // Resti di un'installazione interrotta.
    let _ = std::fs::remove_dir_all(&download_dir);
    let _ = std::fs::remove_dir_all(&staging_dir);
    std::fs::create_dir_all(&download_dir)?;

    let total_bytes = files.iter().map(|f| f.size()).sum();
    let mut done_bytes = 0;
    let mut archives = Vec::new();

    for file in files {
        let path = download_dir.join(file.name());
        let url = format!("{base_url}/{}", file.name());
        download(http, &url, &path, file, |chunk| {
            done_bytes += chunk;
            on_progress(Progress {
                phase: Phase::Download,
                done_bytes,
                total_bytes,
            });
        })
        .await?;
        archives.push(path);
    }

    on_progress(Progress {
        phase: Phase::Extract,
        done_bytes: total_bytes,
        total_bytes,
    });

    let staging = staging_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        std::fs::create_dir_all(&staging)?;
        for archive in &archives {
            let name = archive.to_string_lossy();
            if name.ends_with(".tar.bz2") {
                extract_tar_bz2(archive, &staging)?;
                continue;
            }
            if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
                extract_tar_gz(archive, &staging)?;
                continue;
            }
            let mut zip = zip::ZipArchive::new(File::open(archive)?)
                .map_err(|e| Error::msg(format!("archivio non valido: {e}")))?;
            // `extract` rifiuta i percorsi che uscirebbero dalla cartella di destinazione.
            zip.extract(&staging)
                .map_err(|e| Error::msg(format!("estrazione non riuscita: {e}")))?;
        }
        Ok(())
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))??;

    // Si sostituisce la cartella definitiva solo a estrazione completata.
    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&staging_dir, &final_dir)?;
    let _ = std::fs::remove_dir_all(&download_dir);
    Ok(final_dir)
}

/// Estrae un `.tar.bz2` (sherpa-onnx e le voci Piper, ADR 0032). Su Linux
/// l'archivio `sherpa-onnx-*-shared-lib.tar.bz2` contiene collegamenti
/// simbolici SONAME (`libonnxruntime.so -> libonnxruntime.so.1…`): si
/// ammettono solo collegamenti relativi che restano dentro la destinazione.
fn extract_tar_bz2(archive: &Path, destination: &Path) -> Result<()> {
    let decoder = bzip2::read::BzDecoder::new(std::io::BufReader::new(File::open(archive)?));
    extract_tar(decoder, destination, true)
}

/// Estrae un `.tar.gz` (build Linux di llama.cpp e whisper.cpp). Oltre a file
/// e cartelle, ammette solo collegamenti relativi interni all'archivio.
fn extract_tar_gz(archive: &Path, destination: &Path) -> Result<()> {
    let decoder = flate2::read::GzDecoder::new(std::io::BufReader::new(File::open(archive)?));
    extract_tar(decoder, destination, true)
}

/// Estrae un archivio tar controllando ogni voce.
fn extract_tar(
    reader: impl std::io::Read,
    destination: &Path,
    allow_internal_links: bool,
) -> Result<()> {
    let invalid = |e: std::io::Error| Error::msg(format!("estrazione non riuscita: {e}"));
    // `unpack_in` controlla i percorsi rispetto alla cartella, che deve esistere.
    std::fs::create_dir_all(destination)?;
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries().map_err(invalid)? {
        let mut entry = entry.map_err(invalid)?;
        let kind = entry.header().entry_type();
        if kind.is_file() || kind.is_dir() {
            if !entry.unpack_in(destination).map_err(invalid)? {
                return Err(Error::msg(
                    "estrazione non riuscita: l'archivio contiene percorsi non validi",
                ));
            }
            continue;
        }
        if allow_internal_links
            && (kind.is_symlink() || kind.is_hard_link())
            && let Ok(entry_path) = entry.path()
            && let Some(target) = entry.link_name().map_err(invalid)?
            && is_safe_archive_link(&entry_path, &target, kind.is_hard_link())
        {
            if !entry.unpack_in(destination).map_err(invalid)? {
                return Err(Error::msg(
                    "estrazione non riuscita: l'archivio contiene percorsi non validi",
                ));
            }
            continue;
        }
        return Err(Error::msg(
            "estrazione non riuscita: l'archivio contiene collegamenti o file speciali",
        ));
    }
    Ok(())
}

/// `true` se un collegamento simbolico o fisico in un archivio `.tar` resta
/// strettamente confinato dentro la cartella di estrazione (nessun percorso
/// assoluto, e nessuna risalita `..` oltre la radice dell'archivio).
fn is_safe_archive_link(entry_path: &Path, target: &Path, is_hard_link: bool) -> bool {
    use std::path::Component;
    let mut depth: isize = 0;
    if !is_hard_link {
        if let Some(parent) = entry_path.parent() {
            for c in parent.components() {
                match c {
                    Component::Normal(_) => depth += 1,
                    Component::CurDir => {}
                    _ => return false,
                }
            }
        }
    }
    let mut has_name = false;
    for c in target.components() {
        match c {
            Component::Normal(_) => {
                depth += 1;
                has_name = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    has_name && depth >= 0
}

/// Scarica un file controllandone dimensione e impronta.
async fn download(
    http: &reqwest::Client,
    url: &str,
    path: &Path,
    expected: &impl Archive,
    mut on_chunk: impl FnMut(u64),
) -> Result<()> {
    let mut response = http.get(url).send().await?.error_for_status()?;
    let mut out = File::create(path)?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;

    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        if size > expected.size() {
            return Err(Error::msg(format!(
                "{}: il file scaricato è più grande del previsto",
                expected.name()
            )));
        }
        hasher.update(&chunk);
        out.write_all(&chunk)?;
        on_chunk(chunk.len() as u64);
    }
    out.flush()?;

    let sha256 = hex(&hasher.finalize());
    if size != expected.size() || sha256 != expected.sha256() {
        let _ = std::fs::remove_file(path);
        return Err(Error::msg(format!(
            "{}: il file scaricato non corrisponde a quello atteso (download incompleto o alterato)",
            expected.name()
        )));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tar_bz2_estratto_senza_collegamenti() {
        let dir = std::env::temp_dir().join(format!("tar-bz2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = |name: &str, link: bool| {
            let path = dir.join(name);
            let encoder = bzip2::write::BzEncoder::new(
                File::create(&path).unwrap(),
                bzip2::Compression::fast(),
            );
            let mut builder = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(5);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "voce/tokens.txt", &b"a b c"[..])
                .unwrap();
            if link {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_cksum();
                builder
                    .append_link(&mut header, "voce/fuori", "../../fuori")
                    .unwrap();
            }
            builder.into_inner().unwrap().finish().unwrap();
            path
        };
        let good = archive("buono.tar.bz2", false);
        extract_tar_bz2(&good, &dir.join("a")).unwrap();
        assert_eq!(
            std::fs::read(dir.join("a/voce/tokens.txt")).unwrap(),
            b"a b c"
        );
        let bad = archive("cattivo.tar.bz2", true);
        assert!(extract_tar_bz2(&bad, &dir.join("b")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn le_varianti_dichiarano_file_coerenti() {
        for variant in [Variant::Cuda, Variant::Vulkan, Variant::Cpu] {
            assert!(!variant.files().is_empty());
            for file in variant.files() {
                assert!(
                    file.name.ends_with(".zip") || file.name.ends_with(".tar.gz"),
                    "{}",
                    file.name
                );
                assert_eq!(file.sha256.len(), 64);
                assert!(file.size > 0);
            }
            assert_eq!(
                variant.dir_name(),
                format!("{LLAMA_CPP_BUILD}-{}", variant.id())
            );
        }
        // Il programma vero e proprio porta nel nome la build fissata.
        assert!(Variant::Cuda.files()[0].name.contains(LLAMA_CPP_BUILD));
    }

    #[test]
    fn tar_gz_ammette_solo_collegamenti_nella_stessa_cartella() {
        let dir = std::env::temp_dir().join(format!("tar-gz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, link_target: &str| {
            let path = dir.join(name);
            let encoder = flate2::write::GzEncoder::new(
                File::create(&path).unwrap(),
                flate2::Compression::fast(),
            );
            let mut builder = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "bin/libllama.so.0", &b"test"[..])
                .unwrap();
            let mut link = tar::Header::new_gnu();
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_size(0);
            link.set_cksum();
            builder
                .append_link(&mut link, "bin/libllama.so", link_target)
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
            path
        };
        let good = make("buono.tar.gz", "libllama.so.0");
        extract_tar_gz(&good, &dir.join("ok")).unwrap();
        assert_eq!(
            std::fs::read(dir.join("ok/bin/libllama.so")).unwrap(),
            b"test"
        );
        let bad = make("cattivo.tar.gz", "../../fuori");
        assert!(extract_tar_gz(&bad, &dir.join("no")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn impronta_in_esadecimale() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }
}
