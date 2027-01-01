//! Build più recenti di llama.cpp (ADR 0038): l'ultima release su GitHub,
//! gli archivi di ogni variante e la loro installazione accanto a quelle già
//! presenti.
//!
//! Per queste build l'impronta SHA-256 non può stare nel codice: si usa quella
//! che GitHub calcola per ogni file della release, e un file senza impronta
//! non si scarica.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::install::{self, Archive, Progress, RELEASE_URL, Variant};
use crate::error::{Error, Result};

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases/latest";
const BUILD_RELEASE_API: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases/tags";

/// La versione principale di CUDA della build fissa. Una più recente può
/// chiedere un driver NVIDIA più nuovo: arriverà con una versione dell'app.
const CUDA_MAJOR: u32 = 13;

/// Un archivio di una release, con l'impronta data da GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl Archive for ReleaseFile {
    fn name(&self) -> &str {
        &self.name
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn sha256(&self) -> &str {
        &self.sha256
    }
}

/// L'ultima versione stabile di llama.cpp e la sua build, con i soli archivi
/// che hanno un'impronta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRelease {
    /// La versione stabile (`v1.1.0`).
    pub version: String,
    /// La build che la versione indica (`b12774`): gli archivi stanno lì.
    pub build: String,
    /// Data di pubblicazione (ISO 8601), se GitHub la dà.
    pub published_at: Option<String>,
    files: Vec<ReleaseFile>,
}

/// Il numero di una build (`b12110` → 12110), anche dal nome della cartella
/// di installazione (`b12110-cuda`). `None` per nomi di altra forma.
pub fn build_number(name: &str) -> Option<u64> {
    let digits = name.strip_prefix('b')?;
    let digits = digits.split_once('-').map_or(digits, |(d, _)| d);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[derive(Deserialize)]
pub(crate) struct GhRelease {
    pub(crate) tag_name: String,
    #[serde(default)]
    pub(crate) published_at: Option<String>,
    #[serde(default)]
    pub(crate) draft: bool,
    #[serde(default)]
    pub(crate) prerelease: bool,
    #[serde(default)]
    pub(crate) assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
pub(crate) struct GhAsset {
    name: String,
    size: u64,
    /// `sha256:<64 cifre esadecimali>`; manca nelle release più vecchie.
    #[serde(default)]
    digest: Option<String>,
}

/// L'impronta SHA-256 dal campo `digest` di GitHub, se ha la forma attesa.
fn sha256_of(digest: Option<&str>) -> Option<String> {
    let hex = digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

/// Il nome di un file è sicuro da usare in un indirizzo e in un percorso.
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !name.starts_with('.')
}

/// Il file della versione stabile che dice a quale build corrisponde.
const BUILD_TAG_FILE: &str = "nightly-tag.txt";

/// Una versione stabile: `v` seguita da numeri separati da punti (`v1.1.0`).
fn stable_version(tag: &str) -> bool {
    tag.strip_prefix('v').is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    })
}

pub(crate) fn read_release(json: &str) -> Result<GhRelease> {
    serde_json::from_str(json)
        .map_err(|e| Error::msg(format!("risposta di GitHub non valida: {e}")))
}

/// Gli archivi della release che hanno un nome sicuro e un'impronta.
pub(crate) fn release_files(assets: Vec<GhAsset>) -> Vec<ReleaseFile> {
    assets
        .into_iter()
        .filter(|a| safe_file_name(&a.name) && a.size > 0)
        .filter_map(|a| {
            Some(ReleaseFile {
                sha256: sha256_of(a.digest.as_deref())?,
                name: a.name,
                size: a.size,
            })
        })
        .collect()
}

/// La versione stabile più recente (`releases/latest`): il suo nome, la
/// data e il file che indica la build. Dal 2026 llama.cpp pubblica versioni
/// stabili (`v0.9.0`, `v1.1.0`) senza archivi; quelli stanno nella build
/// indicata, una delle build di ogni giorno, marcate come pre-release.
pub fn parse_stable(json: &str) -> Result<(String, Option<String>, ReleaseFile)> {
    let release = read_release(json)?;
    if release.draft || release.prerelease || !stable_version(&release.tag_name) {
        return Err(Error::msg(format!(
            "versione di llama.cpp inattesa: {}",
            release.tag_name
        )));
    }
    let tag_file = release_files(release.assets)
        .into_iter()
        .find(|f| f.name == BUILD_TAG_FILE && f.size <= 64)
        .ok_or_else(|| {
            Error::msg(format!(
                "la versione {} di llama.cpp non dice a quale build corrisponde",
                release.tag_name
            ))
        })?;
    Ok((release.tag_name, release.published_at, tag_file))
}

/// La build scritta in `nightly-tag.txt` (`b12774`).
pub fn parse_build_tag(text: &str) -> Result<String> {
    let tag = text.trim();
    build_number(tag)
        .filter(|_| !tag.contains('-'))
        .map(|_| tag.to_string())
        .ok_or_else(|| Error::msg("build di llama.cpp non valida"))
}

/// La release della build (`releases/tags/b12774`), con gli archivi.
pub fn parse_build_release(
    json: &str,
    version: String,
    published_at: Option<String>,
) -> Result<LatestRelease> {
    let release = read_release(json)?;
    if release.draft || parse_build_tag(&release.tag_name).is_err() {
        return Err(Error::msg(format!(
            "build di llama.cpp inattesa: {}",
            release.tag_name
        )));
    }
    Ok(LatestRelease {
        version,
        build: release.tag_name,
        published_at,
        files: release_files(release.assets),
    })
}

impl LatestRelease {
    pub fn number(&self) -> u64 {
        build_number(&self.build).unwrap_or(0)
    }

    fn file(&self, name: &str) -> Option<&ReleaseFile> {
        self.files.iter().find(|f| f.name == name)
    }

    /// Gli archivi di una variante per la piattaforma corrente (Windows x64 o
    /// Linux x64), o `None` se nella release ne manca qualcuno.
    pub fn files(&self, variant: Variant) -> Option<Vec<ReleaseFile>> {
        let build = &self.build;
        #[cfg(target_os = "linux")]
        {
            match variant {
                Variant::Vulkan => Some(vec![
                    self.file(&format!("llama-{build}-bin-ubuntu-vulkan-x64.tar.gz"))?
                        .clone(),
                ]),
                Variant::Cpu => Some(vec![
                    self.file(&format!("llama-{build}-bin-ubuntu-x64.tar.gz"))?
                        .clone(),
                ]),
                Variant::Cuda => {
                    let prefix = format!("llama-{build}-bin-ubuntu-cuda-");
                    let mut versions: Vec<(u32, u32, &str)> = self
                        .files
                        .iter()
                        .filter_map(|f| {
                            let version =
                                f.name.strip_prefix(&prefix)?.strip_suffix("-x64.tar.gz")?;
                            let (major, minor) = version.split_once('.')?;
                            Some((major.parse().ok()?, minor.parse().ok()?, version))
                        })
                        .filter(|(major, _, _)| *major == CUDA_MAJOR)
                        .collect();
                    versions.sort_by_key(|&(major, minor, _)| std::cmp::Reverse((major, minor)));
                    versions.into_iter().find_map(|(_, _, version)| {
                        let program = self.file(&format!("{prefix}{version}-x64.tar.gz"))?;
                        let runtime = self
                            .file(&format!(
                                "cudart-llama-{build}-bin-ubuntu-cuda-{version}-x64.tar.gz"
                            ))
                            .or_else(|| {
                                self.file(&format!(
                                    "cudart-llama-bin-ubuntu-cuda-{version}-x64.tar.gz"
                                ))
                            })?;
                        Some(vec![program.clone(), runtime.clone()])
                    })
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            match variant {
                Variant::Vulkan => Some(vec![
                    self.file(&format!("llama-{build}-bin-win-vulkan-x64.zip"))?
                        .clone(),
                ]),
                Variant::Cpu => Some(vec![
                    self.file(&format!("llama-{build}-bin-win-cpu-x64.zip"))?
                        .clone(),
                ]),
                Variant::Cuda => {
                    // Le versioni di CUDA della release, dalla più recente.
                    let prefix = format!("llama-{build}-bin-win-cuda-");
                    let mut versions: Vec<(u32, u32, &str)> = self
                        .files
                        .iter()
                        .filter_map(|f| {
                            let version = f.name.strip_prefix(&prefix)?.strip_suffix("-x64.zip")?;
                            let (major, minor) = version.split_once('.')?;
                            Some((major.parse().ok()?, minor.parse().ok()?, version))
                        })
                        .filter(|(major, _, _)| *major == CUDA_MAJOR)
                        .collect();
                    versions.sort_by_key(|&(major, minor, _)| std::cmp::Reverse((major, minor)));
                    versions.into_iter().find_map(|(_, _, version)| {
                        let program = self.file(&format!("{prefix}{version}-x64.zip"))?;
                        let runtime =
                            self.file(&format!("cudart-llama-bin-win-cuda-{version}-x64.zip"))?;
                        Some(vec![program.clone(), runtime.clone()])
                    })
                }
            }
        }
    }
}

/// Una richiesta breve a GitHub; il corpo non oltre `limit` byte.
pub(crate) async fn get(http: &reqwest::Client, url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut response = http
        .get(url)
        // GitHub rifiuta le richieste all'API senza User-Agent.
        .header(reqwest::header::USER_AGENT, "PersonAIly-Hub")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| Error::msg(format!("GitHub non risponde: {e}")))?;
    if !response.status().is_success() {
        return Err(Error::msg(format!(
            "GitHub ha risposto {}",
            response.status()
        )));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| Error::msg(format!("GitHub non risponde: {e}")))?
    {
        body.extend_from_slice(&chunk);
        if body.len() > limit {
            return Err(Error::msg("risposta di GitHub troppo grande"));
        }
    }
    Ok(body)
}

/// Chiede a GitHub l'ultima versione stabile di llama.cpp e gli archivi
/// della build che indica.
pub async fn fetch_latest(http: &reqwest::Client) -> Result<LatestRelease> {
    const JSON_LIMIT: usize = 4 * 1024 * 1024;
    let stable = get(http, LATEST_RELEASE_API, JSON_LIMIT).await?;
    let (version, published_at, tag_file) = parse_stable(&String::from_utf8_lossy(&stable))?;

    // Il file con la build si controlla come gli archivi: dimensione e impronta.
    let url = format!("{RELEASE_URL}/{version}/{BUILD_TAG_FILE}");
    let tag = get(http, &url, tag_file.size as usize).await?;
    let sha256: String = Sha256::digest(&tag)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if tag.len() as u64 != tag_file.size || sha256 != tag_file.sha256 {
        return Err(Error::msg(
            "il file con la build di llama.cpp non corrisponde a quello atteso",
        ));
    }
    let build = parse_build_tag(&String::from_utf8_lossy(&tag))?;

    let url = format!("{BUILD_RELEASE_API}/{build}");
    let json = get(http, &url, JSON_LIMIT).await?;
    parse_build_release(&String::from_utf8_lossy(&json), version, published_at)
}

/// Scarica e installa una variante della release in `bin_dir`, accanto alle
/// build già presenti. Restituisce la cartella di installazione.
pub async fn install_release(
    http: &reqwest::Client,
    bin_dir: &Path,
    release: &LatestRelease,
    variant: Variant,
    on_progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    let files = release.files(variant).ok_or_else(|| {
        Error::msg("La release più recente di llama.cpp non ha ancora i file per questa variante.")
    })?;
    let base = format!("{RELEASE_URL}/{}", release.build);
    let dir_name = format!("{}-{}", release.build, variant.id());
    install::install_archives(http, bin_dir, &dir_name, &base, &files, on_progress).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    /// Una build come quelle di ogni giorno: marcata pre-release.
    fn sample() -> String {
        serde_json::json!({
            "tag_name": "b12345",
            "published_at": "2026-12-02T08:00:00Z",
            "draft": false,
            "prerelease": true,
            "assets": [
                { "name": "llama-b12345-bin-win-cuda-12.4-x64.zip", "size": 10, "digest": digest('1') },
                { "name": "cudart-llama-bin-win-cuda-12.4-x64.zip", "size": 11, "digest": digest('2') },
                { "name": "llama-b12345-bin-win-cuda-13.1-x64.zip", "size": 12, "digest": digest('3') },
                { "name": "cudart-llama-bin-win-cuda-13.1-x64.zip", "size": 13, "digest": digest('4') },
                // CUDA 13.5 senza le sue librerie: non si può usare.
                { "name": "llama-b12345-bin-win-cuda-13.5-x64.zip", "size": 14, "digest": digest('5') },
                { "name": "llama-b12345-bin-win-vulkan-x64.zip", "size": 15, "digest": digest('a') },
                // Senza impronta: non si scarica.
                { "name": "llama-b12345-bin-win-cpu-x64.zip", "size": 16 },
                { "name": "llama-b12345-bin-ubuntu-cuda-12.4-x64.tar.gz", "size": 10, "digest": digest('1') },
                { "name": "cudart-llama-b12345-bin-ubuntu-cuda-12.4-x64.tar.gz", "size": 11, "digest": digest('2') },
                { "name": "llama-b12345-bin-ubuntu-cuda-13.1-x64.tar.gz", "size": 12, "digest": digest('3') },
                { "name": "cudart-llama-b12345-bin-ubuntu-cuda-13.1-x64.tar.gz", "size": 13, "digest": digest('4') },
                { "name": "llama-b12345-bin-ubuntu-cuda-13.5-x64.tar.gz", "size": 14, "digest": digest('5') },
                { "name": "llama-b12345-bin-ubuntu-vulkan-x64.tar.gz", "size": 15, "digest": digest('a') },
                { "name": "llama-b12345-bin-ubuntu-x64.tar.gz", "size": 16 },
                { "name": "../fuori.zip", "size": 17, "digest": digest('b') },
            ]
        })
        .to_string()
    }

    #[test]
    fn numero_della_build() {
        assert_eq!(build_number("b12110"), Some(12110));
        assert_eq!(build_number("b12110-cuda"), Some(12110));
        assert_eq!(build_number("b9999-cpu"), Some(9999));
        assert_eq!(build_number("mia-copia"), None);
        assert_eq!(build_number("b"), None);
        assert_eq!(build_number("b12a"), None);
        // Per numero, non in ordine alfabetico.
        assert!(build_number("b9999") < build_number("b12110"));
    }

    #[test]
    fn sceglie_gli_archivi_di_ogni_variante() {
        let release = parse_build_release(&sample(), "v1.1.0".into(), None).unwrap();
        assert_eq!(release.build, "b12345");
        assert_eq!(release.version, "v1.1.0");
        assert_eq!(release.number(), 12345);

        let cuda = release.files(Variant::Cuda).unwrap();
        let names: Vec<&str> = cuda.iter().map(|f| f.name.as_str()).collect();
        // La 13.x più recente che ha anche le librerie; mai la 12.x.
        #[cfg(target_os = "linux")]
        assert_eq!(
            names,
            [
                "llama-b12345-bin-ubuntu-cuda-13.1-x64.tar.gz",
                "cudart-llama-b12345-bin-ubuntu-cuda-13.1-x64.tar.gz"
            ]
        );
        #[cfg(not(target_os = "linux"))]
        assert_eq!(
            names,
            [
                "llama-b12345-bin-win-cuda-13.1-x64.zip",
                "cudart-llama-bin-win-cuda-13.1-x64.zip"
            ]
        );
        assert_eq!(cuda[0].sha256, "3".repeat(64));

        assert_eq!(release.files(Variant::Vulkan).unwrap()[0].size, 15);
        // L'archivio senza impronta non c'è: la variante non si propone.
        assert_eq!(release.files(Variant::Cpu), None);
        assert!(release.files.iter().all(|f| !f.name.contains('/')));
    }

    #[test]
    fn la_versione_stabile_indica_la_build() {
        // Come la v1.1.0 del 26-11-2026: un solo file, con il nome della build.
        let stable = |tag: &str, prerelease: bool, digest: Option<String>| {
            serde_json::json!({
                "tag_name": tag,
                "published_at": "2026-11-26T09:16:47Z",
                "prerelease": prerelease,
                "assets": [{ "name": "nightly-tag.txt", "size": 7, "digest": digest }]
            })
            .to_string()
        };
        let (version, date, file) =
            parse_stable(&stable("v1.1.0", false, Some(digest('c')))).unwrap();
        assert_eq!(version, "v1.1.0");
        assert_eq!(date.as_deref(), Some("2026-11-26T09:16:47Z"));
        assert_eq!((file.name.as_str(), file.size), ("nightly-tag.txt", 7));
        // Pre-release, nomi che non sono versioni, file senza impronta: no.
        assert!(parse_stable(&stable("v1.1.0", true, Some(digest('c')))).is_err());
        assert!(parse_stable(&stable("b12774", false, Some(digest('c')))).is_err());
        assert!(parse_stable(&stable("v1..0", false, Some(digest('c')))).is_err());
        assert!(parse_stable(&stable("v1.1.0", false, None)).is_err());

        assert_eq!(parse_build_tag("b12774\n").unwrap(), "b12774");
        assert!(parse_build_tag("b12774-cuda").is_err());
        assert!(parse_build_tag("../b1").is_err());
    }

    #[test]
    fn rifiuta_build_dal_nome_inatteso() {
        let mut json: serde_json::Value = serde_json::from_str(&sample()).unwrap();
        json["tag_name"] = "master-abc".into();
        assert!(parse_build_release(&json.to_string(), "v1.1.0".into(), None).is_err());
        json["tag_name"] = "b12345".into();
        json["draft"] = true.into();
        assert!(parse_build_release(&json.to_string(), "v1.1.0".into(), None).is_err());
    }

    /// Chiede davvero a GitHub (solo i metadati, nessun archivio):
    /// `cargo test -p app-core github_dal_vivo -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "richiede la rete"]
    async fn github_dal_vivo() {
        let release = fetch_latest(&reqwest::Client::new()).await.unwrap();
        println!(
            "{} → {} ({:?})",
            release.version, release.build, release.published_at
        );
        for variant in Variant::ALL {
            let files = release.files(variant).expect("archivi della variante");
            println!(
                "{variant:?}: {:?}",
                files.iter().map(|f| (&f.name, f.size)).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn la_build_fissa_usa_cuda_della_stessa_versione_principale() {
        let name = Variant::Cuda.files()[0].name;
        assert!(name.contains(&format!("-cuda-{CUDA_MAJOR}.")));
    }
}
