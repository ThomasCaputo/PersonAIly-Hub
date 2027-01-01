//! Creazione e modifica di video tramite servizi cloud (ADR 0040, fasi 4 e 5):
//! OpenAI (Videos API `/v1/videos` e `/v1/videos/{id}/remix`, modelli Sora) e
//! Google (Gemini API `predictLongRunning`, modelli Veo).
//!
//! Usa i provider già configurati dall'utente (ADR 0005), con le loro chiavi
//! nel portachiavi. Entrambe le API sono asincrone: avviano il lavoro,
//! interrogano lo stato fino al completamento (con supporto a "Interrompi")
//! e scaricano l'MP4 finale.

use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};

use crate::chat;
use crate::error::{Error, Result};
use crate::media::{CloudMediaModel, CloudMediaService};
use crate::providers::Provider;
use crate::providers::images::{cloud_image_http_error, detect_service, google_native_base};
use crate::transcription::Cancel;

/// Ogni quanto si chiede lo stato di un video cloud in generazione.
const DEFAULT_POLL: Duration = Duration::from_secs(3);

/// Elenco iniziale di modelli video, usato finché l'utente non aggiorna
/// l'elenco dal servizio (o se il servizio non li elenca tutti).
pub fn default_models(service: CloudMediaService) -> Vec<CloudMediaModel> {
    let entries: &[(&str, &str)] = match service {
        CloudMediaService::OpenAi => &[("sora-2", "Sora 2"), ("sora-2-pro", "Sora 2 Pro")],
        CloudMediaService::Google => &[
            ("veo-3.1-generate-preview", "Veo 3.1"),
            ("veo-3.1-fast-generate-preview", "Veo 3.1 Fast"),
            ("veo-3.0-generate-preview", "Veo 3.0"),
        ],
    };
    entries
        .iter()
        .map(|(id, name)| CloudMediaModel {
            id: (*id).into(),
            name: (*name).into(),
        })
        .collect()
}

/// Se un modello di OpenAI è un modello per video.
pub fn is_openai_video_model(id: &str) -> bool {
    let name = id.rsplit('/').next().unwrap_or(id).to_ascii_lowercase();
    name.starts_with("sora")
}

/// Se un modello di Google è un modello Veo per video.
pub fn is_google_video_model(id: &str) -> bool {
    let name = id
        .strip_prefix("models/")
        .unwrap_or(id)
        .to_ascii_lowercase();
    name.starts_with("veo")
}

/// Scarica dal servizio l'elenco aggiornato dei modelli video disponibili.
pub async fn fetch_video_models(
    http: &reqwest::Client,
    provider: &Provider,
    api_key: &str,
) -> Result<Vec<CloudMediaModel>> {
    let service = detect_service(provider).ok_or_else(|| {
        Error::msg("Questo provider non è ancora supportato per la creazione di video.")
    })?;
    fetch_video_models_for(http, service, provider.base(), api_key).await
}

pub(crate) async fn fetch_video_models_for(
    http: &reqwest::Client,
    service: CloudMediaService,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<CloudMediaModel>> {
    let mut models = match service {
        CloudMediaService::OpenAi => {
            let url = format!("{}/models", base_url.trim_end_matches('/'));
            let response = http.get(&url).bearer_auth(api_key).send().await?;
            if !response.status().is_success() {
                return Err(chat::http_error(response).await);
            }
            parse_openai_video_models(&response.json::<Value>().await?)
        }
        CloudMediaService::Google => {
            let native = google_native_base(base_url);
            let url = format!("{native}/models?pageSize=100");
            let response = http
                .get(&url)
                .header("x-goog-api-key", api_key)
                .send()
                .await?;
            if !response.status().is_success() {
                return Err(chat::http_error(response).await);
            }
            parse_google_video_models(&response.json::<Value>().await?)
        }
    };
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

fn parse_openai_video_models(value: &Value) -> Vec<CloudMediaModel> {
    value
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?;
            if !is_openai_video_model(id) {
                return None;
            }
            Some(CloudMediaModel {
                name: m
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_string(),
                id: id.to_string(),
            })
        })
        .collect()
}

fn parse_google_video_models(value: &Value) -> Vec<CloudMediaModel> {
    value
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let raw_name = m.get("name")?.as_str()?;
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
            if !is_google_video_model(id) {
                return None;
            }
            if let Some(methods) = m
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                && !methods
                    .iter()
                    .any(|v| v.as_str() == Some("predictLongRunning"))
            {
                return None;
            }
            let display = m
                .get("displayName")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(id);
            Some(CloudMediaModel {
                id: id.to_string(),
                name: display.to_string(),
            })
        })
        .collect()
}

/// Dati pronti per una chiamata cloud di creazione video.
pub struct CloudVideoCall<'a> {
    pub model: &'a str,
    pub prompt: &'a str,
    pub negative_prompt: Option<&'a str>,
    pub duration_secs: Option<u32>,
    /// OpenAI: risoluzione (`1280x720`…); Google Veo: proporzione (`16:9`…).
    pub format: Option<&'a str>,
    /// Google Veo: risoluzione (`720p`, `1080p`).
    pub quality: Option<&'a str>,
    /// Primo fotogramma facoltativo (PNG).
    pub init_image_png: Option<Vec<u8>>,
    /// Ultimo fotogramma facoltativo (PNG), supportato da Google Veo.
    pub end_image_png: Option<Vec<u8>>,
    /// Identificatore di un video OpenAI già creato su cui chiamare
    /// `POST /v1/videos/{id}/remix` (modifica stile/contenuto).
    pub remix_video_id: Option<&'a str>,
}

/// Risultato scaricato da un servizio cloud video.
pub struct CloudVideoOutput {
    pub mp4: Vec<u8>,
    /// Identificatore lato servizio (es. `vid_...` di OpenAI Sora), salvato per
    /// poter fare il remix in seguito dalla galleria.
    pub remote_id: Option<String>,
}

/// Stato intermedio riportato dal servizio cloud durante la generazione video.
#[derive(Debug, Clone, Copy)]
pub struct CloudVideoProgress {
    pub stage: &'static str,
    pub percent: Option<u32>,
}

/// Avvia la creazione o modifica video sul servizio cloud scelto, attende il
/// risultato e restituisce i byte dell'MP4 (`Ok(None)` se l'utente ha interrotto).
pub(crate) async fn generate(
    http: &reqwest::Client,
    service: CloudMediaService,
    base_url: &str,
    api_key: &str,
    call: CloudVideoCall<'_>,
    cancel: &Cancel,
    on_progress: impl FnMut(CloudVideoProgress),
) -> Result<Option<CloudVideoOutput>> {
    generate_with_poll(
        http,
        service,
        base_url,
        api_key,
        call,
        cancel,
        DEFAULT_POLL,
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn generate_with_poll(
    http: &reqwest::Client,
    service: CloudMediaService,
    base_url: &str,
    api_key: &str,
    call: CloudVideoCall<'_>,
    cancel: &Cancel,
    poll: Duration,
    on_progress: impl FnMut(CloudVideoProgress),
) -> Result<Option<CloudVideoOutput>> {
    match service {
        CloudMediaService::OpenAi => {
            openai_generate(http, base_url, api_key, call, cancel, poll, on_progress).await
        }
        CloudMediaService::Google => {
            google_generate(http, base_url, api_key, call, cancel, poll, on_progress).await
        }
    }
}

fn safe_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn safe_operation_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 320
        && !name.contains("..")
        && !name.starts_with('/')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
}

/// Controlla che l'indirizzo di download del video appartenga allo stesso host
/// del servizio o a `*.googleapis.com`, così la chiave API non parte mai verso
/// domini esterni.
fn allowed_google_download(uri: &str, native_base: &str) -> bool {
    let Ok(target) = reqwest::Url::parse(uri) else {
        return false;
    };
    let Ok(base) = reqwest::Url::parse(native_base) else {
        return false;
    };
    let Some(host) = target.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    if target.scheme() == "https" && host_lower == "generativelanguage.googleapis.com" {
        return true;
    }
    target.scheme() == base.scheme()
        && target.host_str() == base.host_str()
        && target.port_or_known_default() == base.port_or_known_default()
}

async fn openai_generate(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    call: CloudVideoCall<'_>,
    cancel: &Cancel,
    poll: Duration,
    mut on_progress: impl FnMut(CloudVideoProgress),
) -> Result<Option<CloudVideoOutput>> {
    let base = base_url.trim_end_matches('/');
    let size = call.format.filter(|s| !s.is_empty() && *s != "auto");
    let seconds = call.duration_secs.map(|s| s.to_string());
    let remix_id = match call.remix_video_id {
        Some(id) if !safe_video_id(id) => {
            return Err(Error::msg("Identificatore del video di partenza non valido."));
        }
        other => other,
    };

    on_progress(CloudVideoProgress {
        stage: if remix_id.is_none() && call.init_image_png.is_some() {
            "uploading"
        } else {
            "cloud"
        },
        percent: None,
    });

    let request = if let Some(source_id) = remix_id {
        http.post(format!("{base}/videos/{source_id}/remix"))
            .bearer_auth(api_key)
            .json(&json!({ "prompt": call.prompt }))
    } else if let Some(image_png) = call.init_image_png {
        let mut form = reqwest::multipart::Form::new()
            .text("model", call.model.to_string())
            .text("prompt", call.prompt.to_string())
            .part(
                "input_reference",
                reqwest::multipart::Part::bytes(image_png)
                    .file_name("start.png")
                    .mime_str("image/png")
                    .map_err(|e| Error::msg(e.to_string()))?,
            );
        if let Some(secs) = seconds {
            form = form.text("seconds", secs);
        }
        if let Some(size) = size {
            form = form.text("size", size.to_string());
        }
        http.post(format!("{base}/videos"))
            .bearer_auth(api_key)
            .multipart(form)
    } else {
        let mut body = json!({
            "model": call.model,
            "prompt": call.prompt,
        });
        if let Some(secs) = seconds {
            body["seconds"] = json!(secs);
        }
        if let Some(size) = size {
            body["size"] = json!(size);
        }
        http.post(format!("{base}/videos"))
            .bearer_auth(api_key)
            .json(&body)
    };

    let response = tokio::select! {
        res = request.send() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    if !response.status().is_success() {
        return Err(cloud_image_http_error(response).await);
    }
    let created: Value = tokio::select! {
        res = response.json() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    let video_id = created
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| safe_video_id(id))
        .ok_or_else(|| Error::msg("Il servizio non ha restituito l'identificatore del video."))?
        .to_string();

    let poll_started = std::time::Instant::now();
    const MAX_VIDEO_WAIT: Duration = Duration::from_secs(30 * 60);
    let mut status_val = created;
    loop {
        if poll_started.elapsed() > MAX_VIDEO_WAIT {
            return Err(Error::msg(
                "La generazione del video sul servizio cloud ha superato il tempo massimo (30 minuti).",
            ));
        }
        let status = status_val
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("processing");
        let percent = status_val
            .get("progress")
            .and_then(Value::as_u64)
            .map(|p| (p as u32).min(100));
        match status {
            "completed" | "succeeded" => break,
            "failed" | "cancelled" | "expired" => {
                let msg = status_val
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| status_val.get("error").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                return Err(Error::msg(match msg {
                    Some(detail) => format!(
                        "Il servizio ha rifiutato la richiesta: {}",
                        detail.trim_end_matches('.')
                    ),
                    None => format!("Il servizio non ha creato il video ({status})."),
                }));
            }
            _ => {
                on_progress(CloudVideoProgress {
                    stage: "polling",
                    percent,
                });
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(poll) => {}
            _ = cancel.cancelled() => return Ok(None),
        }
        let poll_res = tokio::select! {
            res = http
                .get(format!("{base}/videos/{video_id}"))
                .bearer_auth(api_key)
                .send() => res?,
            _ = cancel.cancelled() => return Ok(None),
        };
        if !poll_res.status().is_success() {
            return Err(cloud_image_http_error(poll_res).await);
        }
        status_val = tokio::select! {
            res = poll_res.json() => res?,
            _ = cancel.cancelled() => return Ok(None),
        };
    }

    on_progress(CloudVideoProgress {
        stage: "downloading",
        percent: Some(100),
    });
    let download = tokio::select! {
        res = http
            .get(format!("{base}/videos/{video_id}/content"))
            .bearer_auth(api_key)
            .header("Accept", "video/mp4")
            .send() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    if !download.status().is_success() {
        return Err(cloud_image_http_error(download).await);
    }
    let bytes = tokio::select! {
        res = download.bytes() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    if bytes.len() < 8 {
        return Err(Error::msg("Il servizio ha restituito un video vuoto."));
    }
    Ok(Some(CloudVideoOutput {
        mp4: bytes.to_vec(),
        remote_id: Some(video_id),
    }))
}

async fn google_generate(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    call: CloudVideoCall<'_>,
    cancel: &Cancel,
    poll: Duration,
    mut on_progress: impl FnMut(CloudVideoProgress),
) -> Result<Option<CloudVideoOutput>> {
    let native = google_native_base(base_url);
    let clean_model = call.model.strip_prefix("models/").unwrap_or(call.model);
    if clean_model.is_empty()
        || clean_model.len() > 128
        || clean_model.contains("..")
        || !clean_model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(Error::msg("Nome del modello Google non valido."));
    }
    let url = format!("{native}/models/{clean_model}:predictLongRunning");

    on_progress(CloudVideoProgress {
        stage: if call.init_image_png.is_some() || call.end_image_png.is_some() {
            "uploading"
        } else {
            "cloud"
        },
        percent: None,
    });

    let mut instance = json!({ "prompt": call.prompt });
    if let Some(img) = call.init_image_png {
        instance["image"] = json!({
            "bytesBase64Encoded": base64::engine::general_purpose::STANDARD.encode(img),
            "mimeType": "image/png",
        });
    }
    if let Some(end) = call.end_image_png {
        instance["lastFrame"] = json!({
            "bytesBase64Encoded": base64::engine::general_purpose::STANDARD.encode(end),
            "mimeType": "image/png",
        });
    }

    let mut params = serde_json::Map::new();
    params.insert("sampleCount".into(), json!(1));
    if let Some(aspect) = call.format.filter(|s| !s.is_empty() && *s != "auto") {
        params.insert("aspectRatio".into(), json!(aspect));
    }
    if let Some(resolution) = call.quality.filter(|s| !s.is_empty() && *s != "auto") {
        params.insert("resolution".into(), json!(resolution));
    }
    if let Some(secs) = call.duration_secs {
        params.insert("durationSeconds".into(), json!(secs));
    }
    if let Some(neg) = call
        .negative_prompt
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        params.insert("negativePrompt".into(), json!(neg));
    }

    let body = json!({
        "instances": [instance],
        "parameters": Value::Object(params),
    });

    let response = tokio::select! {
        res = http
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    if !response.status().is_success() {
        return Err(cloud_image_http_error(response).await);
    }
    let mut op: Value = tokio::select! {
        res = response.json() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    let op_name = op
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| safe_operation_name(n))
        .ok_or_else(|| Error::msg("Il servizio non ha restituito l'operazione del video."))?
        .to_string();

    let poll_started = std::time::Instant::now();
    const MAX_VIDEO_WAIT: Duration = Duration::from_secs(30 * 60);
    while !op.get("done").and_then(Value::as_bool).unwrap_or(false) {
        if poll_started.elapsed() > MAX_VIDEO_WAIT {
            return Err(Error::msg(
                "La generazione del video sul servizio cloud ha superato il tempo massimo (30 minuti).",
            ));
        }
        on_progress(CloudVideoProgress {
            stage: "polling",
            percent: None,
        });
        tokio::select! {
            _ = tokio::time::sleep(poll) => {}
            _ = cancel.cancelled() => return Ok(None),
        }
        let poll_res = tokio::select! {
            res = http
                .get(format!("{native}/{op_name}"))
                .header("x-goog-api-key", api_key)
                .send() => res?,
            _ = cancel.cancelled() => return Ok(None),
        };
        if !poll_res.status().is_success() {
            return Err(cloud_image_http_error(poll_res).await);
        }
        op = tokio::select! {
            res = poll_res.json() => res?,
            _ = cancel.cancelled() => return Ok(None),
        };
    }

    if let Some(err) = op.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("errore sconosciuto");
        return Err(Error::msg(format!(
            "Il servizio ha rifiutato la richiesta: {}",
            msg.trim_end_matches('.')
        )));
    }

    let video_resp = op
        .pointer("/response/generateVideoResponse")
        .or_else(|| op.get("response"));

    if let Some(reasons) = video_resp
        .and_then(|r| r.get("raiMediaFilteredReasons"))
        .and_then(Value::as_array)
    {
        let joined: Vec<&str> = reasons
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !joined.is_empty() {
            return Err(Error::msg(format!(
                "Il servizio ha rifiutato la richiesta: {}",
                joined.join("; ")
            )));
        }
    }

    let sample = video_resp
        .and_then(|r| r.get("generatedSamples"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|s| s.get("video"))
        .ok_or_else(|| Error::msg("Il servizio non ha restituito nessun video."))?;

    if let Some(b64) = sample.get("bytesBase64Encoded").and_then(Value::as_str)
        && !b64.trim().is_empty()
    {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| Error::msg("Il video ricevuto dal servizio non è valido."))?;
        return Ok(Some(CloudVideoOutput {
            mp4: raw,
            remote_id: None,
        }));
    }

    let uri = sample
        .get("uri")
        .and_then(Value::as_str)
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| Error::msg("Il servizio non ha restituito l'indirizzo del video."))?;
    if !allowed_google_download(uri, &native) {
        return Err(Error::msg(
            "L'indirizzo di download del video non appartiene a Google.",
        ));
    }

    on_progress(CloudVideoProgress {
        stage: "downloading",
        percent: Some(100),
    });
    // Google Files API spesso risponde con un 302 verso un URL firmato su un
    // altro dominio (`*.googleusercontent.com`): non bisogna inoltrare
    // `x-goog-api-key` all'host esterno.
    let no_redir = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let initial = tokio::select! {
        res = no_redir
            .get(uri)
            .header("x-goog-api-key", api_key)
            .send() => res?,
        _ = cancel.cancelled() => return Ok(None),
    };
    let mut download = if initial.status().is_redirection() {
        let loc = initial
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| Error::msg("Rinvio del download video senza destinazione."))?;
        let next = reqwest::Url::parse(uri)
            .and_then(|base| base.join(loc))
            .map_err(|_| Error::msg("Indirizzo di rinvio del video non valido."))?;
        let same_origin = allowed_google_download(next.as_str(), &native);
        if next.scheme() != "https" && !same_origin {
            return Err(Error::msg(
                "Rinvio del download video verso un indirizzo non sicuro.",
            ));
        }
        let mut req = http.get(next);
        if same_origin {
            req = req.header("x-goog-api-key", api_key);
        }
        tokio::select! {
            res = req.send() => res?,
            _ = cancel.cancelled() => return Ok(None),
        }
    } else {
        initial
    };
    if !download.status().is_success() {
        return Err(cloud_image_http_error(download).await);
    }
    let mut mp4 = Vec::new();
    while let Some(chunk) = tokio::select! {
        c = download.chunk() => c?,
        _ = cancel.cancelled() => return Ok(None),
    } {
        if (mp4.len() + chunk.len()) as u64 > crate::video::MAX_INPUT_VIDEO_BYTES {
            return Err(Error::msg("Il video scaricato supera il limite di 512 MB."));
        }
        mp4.extend_from_slice(&chunk);
    }
    if mp4.len() < 8 {
        return Err(Error::msg("Il servizio ha restituito un video vuoto."));
    }
    Ok(Some(CloudVideoOutput {
        mp4,
        remote_id: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_server(
        responses: Vec<(u16, &'static str, Vec<u8>)>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, mime, body) in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut content_len = 0usize;
                let mut header_end = None;
                loop {
                    let n = stream.read(&mut chunk).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&buf[..pos]);
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_len
                    {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&buf).into_owned());
                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(&body).await.unwrap();
            }
            seen
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn filtra_modelli_video_openai_e_google() {
        let openai = parse_openai_video_models(&json!({
            "data": [
                {"id": "gpt-image-2"},
                {"id": "sora-2"},
                {"id": "sora-2-pro"}
            ]
        }));
        let ids: Vec<&str> = openai.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["sora-2", "sora-2-pro"]);

        let google = parse_google_video_models(&json!({
            "models": [
                {
                    "name": "models/gemini-2.5-flash-image",
                    "displayName": "Gemini Image",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/veo-3.1-generate-preview",
                    "displayName": "Veo 3.1",
                    "supportedGenerationMethods": ["predictLongRunning"]
                }
            ]
        }));
        assert_eq!(google.len(), 1);
        assert_eq!(google[0].id, "veo-3.1-generate-preview");
        assert_eq!(google[0].name, "Veo 3.1");
    }

    #[tokio::test]
    async fn openai_video_asincrono_e_download() {
        let fake_mp4 = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isom".to_vec();
        let (base, handle) = mock_server(vec![
            (
                200,
                "application/json",
                json!({ "id": "vid_123", "status": "queued", "progress": 0 })
                    .to_string()
                    .into_bytes(),
            ),
            (
                200,
                "application/json",
                json!({ "id": "vid_123", "status": "completed", "progress": 100 })
                    .to_string()
                    .into_bytes(),
            ),
            (200, "video/mp4", fake_mp4.clone()),
        ])
        .await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let cancel = Cancel::default();
        let mut stages = Vec::new();
        let bytes = generate_with_poll(
            &http,
            CloudMediaService::OpenAi,
            &format!("{base}/v1"),
            "sk-test",
            CloudVideoCall {
                model: "sora-2",
                prompt: "un gatto al sole",
                negative_prompt: None,
                duration_secs: Some(4),
                format: Some("1280x720"),
                quality: None,
                init_image_png: None,
                end_image_png: None,
                remix_video_id: None,
            },
            &cancel,
            Duration::from_millis(5),
            |p| stages.push((p.stage, p.percent)),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(bytes.mp4, fake_mp4);
        assert_eq!(bytes.remote_id.as_deref(), Some("vid_123"));
        assert!(stages.iter().any(|(s, _)| *s == "polling"));
        assert!(stages.iter().any(|(s, _)| *s == "downloading"));
        let reqs = handle.await.unwrap();
        assert!(reqs[0].starts_with("POST /v1/videos "));
        assert!(reqs[0].contains("\"seconds\":\"4\""));
        assert!(reqs[0].contains("\"size\":\"1280x720\""));
        assert!(reqs[1].starts_with("GET /v1/videos/vid_123 "));
        assert!(reqs[2].starts_with("GET /v1/videos/vid_123/content "));
    }

    #[tokio::test]
    async fn google_veo_con_primo_e_ultimo_fotogramma() {
        let fake_mp4 = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42".to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let download_uri = format!("{base}/v1beta/files/clip1:download?alt=media");
        let fake_mp4_clone = fake_mp4.clone();
        let handle = tokio::spawn(async move {
            let responses = vec![
                (
                    200u16,
                    "application/json",
                    json!({ "name": "operations/op-1", "done": false })
                        .to_string()
                        .into_bytes(),
                ),
                (
                    200u16,
                    "application/json",
                    json!({
                        "name": "operations/op-1",
                        "done": true,
                        "response": {
                            "generateVideoResponse": {
                                "generatedSamples": [
                                    { "video": { "uri": download_uri } }
                                ]
                            }
                        }
                    })
                    .to_string()
                    .into_bytes(),
                ),
                (200u16, "video/mp4", fake_mp4_clone),
            ];
            let mut seen = Vec::new();
            for (status, mime, body) in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut content_len = 0usize;
                let mut header_end = None;
                loop {
                    let n = stream.read(&mut chunk).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&buf[..pos]);
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_len
                    {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&buf).into_owned());
                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(&body).await.unwrap();
            }
            seen
        });

        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let cancel = Cancel::default();
        let bytes = generate_with_poll(
            &http,
            CloudMediaService::Google,
            &format!("{base}/v1beta/openai"),
            "AIza-test",
            CloudVideoCall {
                model: "veo-3.1-generate-preview",
                prompt: "un'alba sul mare",
                negative_prompt: Some("testo"),
                duration_secs: Some(8),
                format: Some("16:9"),
                quality: Some("720p"),
                init_image_png: Some(b"png1".to_vec()),
                end_image_png: Some(b"png2".to_vec()),
                remix_video_id: None,
            },
            &cancel,
            Duration::from_millis(5),
            |_| {},
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(bytes.mp4, fake_mp4);
        let reqs = handle.await.unwrap();
        assert!(
            reqs[0].starts_with("POST /v1beta/models/veo-3.1-generate-preview:predictLongRunning ")
        );
        assert!(reqs[0].contains("\"lastFrame\""));
        assert!(reqs[0].contains("\"durationSeconds\":8"));
        assert!(reqs[0].contains("\"aspectRatio\":\"16:9\""));
        assert!(reqs[0].contains("\"resolution\":\"720p\""));
        assert!(reqs[1].starts_with("GET /v1beta/operations/op-1 "));
        assert!(reqs[2].starts_with("GET /v1beta/files/clip1:download?alt=media "));
    }

    #[tokio::test]
    async fn openai_video_remix_chiama_endpoint_dedicato() {
        let fake_mp4 = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isom".to_vec();
        let (base, handle) = mock_server(vec![
            (
                200,
                "application/json",
                json!({ "id": "vid_remix_2", "status": "completed", "progress": 100 })
                    .to_string()
                    .into_bytes(),
            ),
            (200, "video/mp4", fake_mp4.clone()),
        ])
        .await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let cancel = Cancel::default();
        let out = generate_with_poll(
            &http,
            CloudMediaService::OpenAi,
            &format!("{base}/v1"),
            "sk-test",
            CloudVideoCall {
                model: "sora-2",
                prompt: "trasformalo in stile acquerello",
                negative_prompt: None,
                duration_secs: None,
                format: None,
                quality: None,
                init_image_png: None,
                end_image_png: None,
                remix_video_id: Some("vid_orig_1"),
            },
            &cancel,
            Duration::from_millis(5),
            |_| {},
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(out.mp4, fake_mp4);
        assert_eq!(out.remote_id.as_deref(), Some("vid_remix_2"));
        let reqs = handle.await.unwrap();
        assert!(reqs[0].starts_with("POST /v1/videos/vid_orig_1/remix "));
        assert!(reqs[0].contains("trasformalo in stile acquerello"));
        assert!(reqs[1].starts_with("GET /v1/videos/vid_remix_2/content "));
    }
}
