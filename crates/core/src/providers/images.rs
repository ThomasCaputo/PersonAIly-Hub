//! Creazione e modifica di immagini tramite servizi cloud (ADR 0040, fase 3):
//! OpenAI (Images API) e Google (Gemini API `generateContent`).
//!
//! Usa i provider già configurati dall'utente (ADR 0005), con le loro chiavi
//! nel portachiavi. Le immagini di uscita vengono sempre normalizzate in PNG
//! così metadati, miniature e galleria lavorano allo stesso modo dei modelli
//! locali.

use base64::Engine;
use serde_json::{Value, json};

use crate::chat;
use crate::error::{Error, Result};
use crate::media::{CloudMediaModel, CloudMediaService};
use crate::picture;
use crate::providers::{Provider, ProviderKind};
use crate::transcription::Cancel;

/// Quante immagini si possono chiedere al massimo in un singolo lavoro cloud.
pub const MAX_CLOUD_IMAGES: u32 = 10;

/// Riconosce se un provider configurato è uno dei servizi cloud supportati per
/// le immagini (OpenAI o Google Gemini).
pub fn detect_service(provider: &Provider) -> Option<CloudMediaService> {
    if provider.kind != ProviderKind::OpenaiCompatible {
        return None;
    }
    let parsed = reqwest::Url::parse(provider.base()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "api.openai.com" || host.ends_with(".openai.com") {
        Some(CloudMediaService::OpenAi)
    } else if host == "generativelanguage.googleapis.com" {
        Some(CloudMediaService::Google)
    } else {
        #[cfg(test)]
        if host == "127.0.0.1" && provider.id.starts_with("openai-e2e") {
            return Some(CloudMediaService::OpenAi);
        }
        None
    }
}

/// L'indirizzo nativo della Gemini API a partire dall'indirizzo salvato per il
/// provider (che per la chat di solito finisce con `/openai`).
pub fn google_native_base(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    let cut = trimmed.len().saturating_sub("/openai".len());
    let without_openai =
        if trimmed.is_char_boundary(cut) && trimmed[cut..].eq_ignore_ascii_case("/openai") {
            trimmed[..cut].trim_end_matches('/')
        } else {
            trimmed
        };
    if let Ok(parsed) = reqwest::Url::parse(without_openai)
        && (parsed.path().is_empty() || parsed.path() == "/")
    {
        return format!("{without_openai}/v1beta");
    }
    without_openai.to_string()
}

/// Elenco iniziale di modelli di immagini, usato finché l'utente non aggiorna
/// l'elenco dal servizio (o se il servizio non li elenca tutti).
pub fn default_models(service: CloudMediaService) -> Vec<CloudMediaModel> {
    let entries: &[(&str, &str)] = match service {
        CloudMediaService::OpenAi => &[
            ("gpt-image-2.5-sunburst", "GPT Image 2.5 Sunburst"),
            ("gpt-image-2.5-flare", "GPT Image 2.5 Flare"),
            ("gpt-image-2", "GPT Image 2"),
            ("gpt-image-1.5", "GPT Image 1.5"),
        ],
        CloudMediaService::Google => &[
            ("gemini-nano-banana-3", "Gemini Nano Banana 3"),
            ("gemini-2.5-flash-image", "Gemini 2.5 Flash Image"),
            ("gemini-3.1-flash-lite-image", "Gemini 3.1 Flash Lite Image"),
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

/// Se un modello di OpenAI è un modello per immagini.
pub fn is_openai_image_model(id: &str) -> bool {
    let name = id.rsplit('/').next().unwrap_or(id).to_ascii_lowercase();
    name.starts_with("gpt-image") || name.starts_with("chatgpt-image") || name.starts_with("dall-e")
}

/// Se un modello di Google Gemini è un modello nativo per generare/modificare
/// immagini tramite `generateContent` (non i vecchi `imagen-*` che hanno un
/// endpoint diverso).
pub fn is_google_image_model(id: &str) -> bool {
    let name = id
        .strip_prefix("models/")
        .unwrap_or(id)
        .to_ascii_lowercase();
    if name.contains("imagen") || name.contains("veo") || name.contains("embed") {
        return false;
    }
    name.contains("image") || name.contains("nano-banana")
}

/// Estrae eventuali modelli di immagini già presenti nell'elenco chat salvato
/// del provider (utile per Google AI Studio senza dover rifare subito una
/// chiamata di rete).
pub fn models_from_provider(
    provider: &Provider,
    service: CloudMediaService,
) -> Vec<CloudMediaModel> {
    let mut found: Vec<CloudMediaModel> = provider
        .models
        .iter()
        .filter(|m| match service {
            CloudMediaService::OpenAi => is_openai_image_model(&m.id),
            CloudMediaService::Google => is_google_image_model(&m.id),
        })
        .map(|m| {
            let id = m.id.strip_prefix("models/").unwrap_or(&m.id).to_string();
            let name = m
                .name
                .strip_prefix("models/")
                .unwrap_or(&m.name)
                .to_string();
            CloudMediaModel { id, name }
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found.dedup_by(|a, b| a.id == b.id);
    found
}

/// Scarica dal servizio l'elenco aggiornato dei modelli di immagini disponibili.
pub async fn fetch_image_models(
    http: &reqwest::Client,
    provider: &Provider,
    api_key: &str,
) -> Result<Vec<CloudMediaModel>> {
    let service = detect_service(provider).ok_or_else(|| {
        Error::msg("Questo provider non è ancora supportato per la creazione di immagini.")
    })?;
    fetch_image_models_for(http, service, provider.base(), api_key).await
}

pub(crate) async fn fetch_image_models_for(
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
            parse_openai_image_models(&response.json::<Value>().await?)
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
            parse_google_image_models(&response.json::<Value>().await?)
        }
    };
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

fn parse_openai_image_models(value: &Value) -> Vec<CloudMediaModel> {
    value
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?;
            if !is_openai_image_model(id) {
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

fn parse_google_image_models(value: &Value) -> Vec<CloudMediaModel> {
    value
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let raw_name = m.get("name")?.as_str()?;
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
            if !is_google_image_model(id) {
                return None;
            }
            // Se il servizio dice i metodi supportati, serve `generateContent`.
            if let Some(methods) = m
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                && !methods
                    .iter()
                    .any(|v| v.as_str() == Some("generateContent"))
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

/// Dati pronti per una chiamata cloud di creazione o modifica immagini.
pub struct CloudImageCall<'a> {
    pub model: &'a str,
    pub prompt: &'a str,
    pub count: u32,
    pub format: Option<&'a str>,
    pub quality: Option<&'a str>,
    /// Immagine sorgente / di partenza (PNG), se si sta modificando o partendo
    /// da un'immagine.
    pub image_png: Option<Vec<u8>>,
    /// Maschera RGBA con trasparenza (alpha = 0 nella zona da rifare), solo per
    /// OpenAI `/images/edits`.
    pub mask_rgba_png: Option<Vec<u8>>,
}

/// Esegue la chiamata sul servizio cloud scelto e restituisce le immagini in
/// formato PNG.
pub(crate) async fn generate(
    http: &reqwest::Client,
    service: CloudMediaService,
    base_url: &str,
    api_key: &str,
    call: CloudImageCall<'_>,
    cancel: &Cancel,
    on_image: impl FnMut(u32),
) -> Result<Vec<Vec<u8>>> {
    match service {
        CloudMediaService::OpenAi => {
            openai_generate(http, base_url, api_key, call, cancel, on_image).await
        }
        CloudMediaService::Google => {
            google_generate(http, base_url, api_key, call, cancel, on_image).await
        }
    }
}

fn is_legacy_dalle(model: &str) -> bool {
    model.to_ascii_lowercase().starts_with("dall-e")
}

/// Normalizza i byte ricevuti dal servizio in PNG (alcuni servizi restituiscono
/// JPEG anche se si chiede un'immagine).
fn normalize_png(bytes: Vec<u8>) -> Result<Vec<u8>> {
    if picture::is_png(&bytes) {
        return Ok(bytes);
    }
    if picture::is_jpeg(&bytes) {
        let decoded = picture::decode(&bytes)?;
        return picture::encode_png(&decoded);
    }
    Err(Error::msg(
        "Il servizio ha restituito un'immagine in un formato non supportato (serve PNG o JPEG).",
    ))
}

async fn openai_generate(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    call: CloudImageCall<'_>,
    cancel: &Cancel,
    mut on_image: impl FnMut(u32),
) -> Result<Vec<Vec<u8>>> {
    let base = base_url.trim_end_matches('/');
    let count = call.count.clamp(1, MAX_CLOUD_IMAGES);
    let legacy = is_legacy_dalle(call.model);
    let size = call.format.filter(|s| !s.is_empty() && *s != "auto");
    let quality = call.quality.filter(|q| !q.is_empty() && *q != "auto");

    on_image(1);

    let request = if let Some(image_png) = call.image_png {
        let mut form = reqwest::multipart::Form::new()
            .text("model", call.model.to_string())
            .text("prompt", call.prompt.to_string())
            .text("n", count.to_string())
            .part(
                "image",
                reqwest::multipart::Part::bytes(image_png)
                    .file_name("image.png")
                    .mime_str("image/png")
                    .map_err(|e| Error::msg(e.to_string()))?,
            );
        if let Some(mask_png) = call.mask_rgba_png {
            form = form.part(
                "mask",
                reqwest::multipart::Part::bytes(mask_png)
                    .file_name("mask.png")
                    .mime_str("image/png")
                    .map_err(|e| Error::msg(e.to_string()))?,
            );
        }
        if let Some(size) = size {
            form = form.text("size", size.to_string());
        }
        if legacy {
            form = form.text("response_format", "b64_json");
        } else {
            form = form.text("output_format", "png");
            if let Some(quality) = quality {
                form = form.text("quality", quality.to_string());
            }
        }
        http.post(format!("{base}/images/edits"))
            .bearer_auth(api_key)
            .multipart(form)
    } else {
        let mut body = json!({
            "model": call.model,
            "prompt": call.prompt,
            "n": count,
        });
        if let Some(size) = size {
            body["size"] = json!(size);
        }
        if legacy {
            body["response_format"] = json!("b64_json");
            if let Some(quality) = quality {
                body["quality"] = json!(if quality == "high" { "hd" } else { "standard" });
            }
        } else {
            body["output_format"] = json!("png");
            if let Some(quality) = quality {
                body["quality"] = json!(quality);
            }
        }
        http.post(format!("{base}/images/generations"))
            .bearer_auth(api_key)
            .json(&body)
    };

    let response = tokio::select! {
        res = request.send() => res?,
        _ = cancel.cancelled() => return Ok(Vec::new()),
    };

    if !response.status().is_success() {
        return Err(cloud_image_http_error(response).await);
    }

    let body: Value = tokio::select! {
        res = response.json() => res?,
        _ = cancel.cancelled() => return Ok(Vec::new()),
    };

    let items = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::msg("Il servizio non ha restituito nessuna immagine."))?;

    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let b64 = item
            .get("b64_json")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Error::msg("La risposta del servizio non contiene i dati dell'immagine.")
            })?;
        let raw = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| Error::msg("L'immagine ricevuta dal servizio non è valida."))?;
        out.push(normalize_png(raw)?);
    }
    if out.is_empty() {
        return Err(Error::msg(
            "Il servizio non ha restituito nessuna immagine.",
        ));
    }
    Ok(out)
}

async fn google_generate(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    call: CloudImageCall<'_>,
    cancel: &Cancel,
    mut on_image: impl FnMut(u32),
) -> Result<Vec<Vec<u8>>> {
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
    let url = format!("{native}/models/{clean_model}:generateContent");
    let count = call.count.clamp(1, MAX_CLOUD_IMAGES);

    let mut parts = vec![json!({ "text": call.prompt })];
    if let Some(image_png) = &call.image_png {
        parts.push(json!({
            "inlineData": {
                "mimeType": "image/png",
                "data": base64::engine::general_purpose::STANDARD.encode(image_png),
            }
        }));
    }

    let mut generation_config = json!({
        "responseModalities": ["TEXT", "IMAGE"],
    });
    let aspect = call.format.filter(|s| !s.is_empty() && *s != "auto");
    let image_size = call.quality.filter(|q| !q.is_empty() && *q != "auto");
    if aspect.is_some() || image_size.is_some() {
        let mut cfg = serde_json::Map::new();
        if let Some(aspect) = aspect {
            cfg.insert("aspectRatio".into(), json!(aspect));
        }
        if let Some(image_size) = image_size {
            cfg.insert("imageSize".into(), json!(image_size));
        }
        generation_config["imageConfig"] = Value::Object(cfg);
    }

    let body = json!({
        "contents": [
            {
                "role": "user",
                "parts": parts,
            }
        ],
        "generationConfig": generation_config,
    });

    let mut out = Vec::with_capacity(count as usize);
    for index in 1..=count {
        if cancel.is_cancelled() {
            return Ok(Vec::new());
        }
        on_image(index);
        let response = tokio::select! {
            res = http
                .post(&url)
                .header("x-goog-api-key", api_key)
                .json(&body)
                .send() => res?,
            _ = cancel.cancelled() => return Ok(Vec::new()),
        };
        if !response.status().is_success() {
            return Err(cloud_image_http_error(response).await);
        }
        let value: Value = tokio::select! {
            res = response.json() => res?,
            _ = cancel.cancelled() => return Ok(Vec::new()),
        };
        let images = extract_google_images(&value)?;
        out.extend(images);
    }

    if out.is_empty() {
        return Err(Error::msg(
            "Il servizio non ha restituito nessuna immagine.",
        ));
    }
    Ok(out)
}

/// Estrae le immagini dalla risposta JSON di Google Gemini, oppure trasforma
/// un eventuale blocco dei filtri in un errore chiaro con il messaggio del
/// servizio (ADR 0040).
fn extract_google_images(value: &Value) -> Result<Vec<Vec<u8>>> {
    if let Some(reason) = value
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
        && !reason.is_empty()
    {
        let detail = value
            .pointer("/promptFeedback/blockReasonMessage")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());
        return Err(Error::msg(match detail {
            Some(msg) => format!(
                "Il servizio ha rifiutato la richiesta ({reason}): {}",
                msg.trim()
            ),
            None => format!("Il servizio ha rifiutato la richiesta ({reason})."),
        }));
    }

    let candidates = value
        .get("candidates")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::msg("Il servizio non ha restituito nessuna immagine."))?;

    let mut images = Vec::new();
    let mut texts = Vec::new();
    let mut finish_reason: Option<&str> = None;
    let mut finish_message: Option<&str> = None;

    for candidate in candidates {
        if finish_reason.is_none() {
            finish_reason = candidate.get("finishReason").and_then(Value::as_str);
        }
        if finish_message.is_none() {
            finish_message = candidate
                .get("finishMessage")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty());
        }
        let parts = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array);
        for part in parts.into_iter().flatten() {
            let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
            if let Some(inline) = inline {
                let mime = inline
                    .get("mimeType")
                    .or_else(|| inline.get("mime_type"))
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                if mime.starts_with("image/")
                    && let Some(data) = inline.get("data").and_then(Value::as_str)
                    && !data.trim().is_empty()
                {
                    let raw = base64::engine::general_purpose::STANDARD
                        .decode(data.trim())
                        .map_err(|_| {
                            Error::msg("L'immagine ricevuta dal servizio non è valida.")
                        })?;
                    images.push(normalize_png(raw)?);
                }
            } else if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                texts.push(text.trim());
            }
        }
    }

    if !images.is_empty() {
        return Ok(images);
    }

    if let Some(reason) = finish_reason
        && reason != "STOP"
    {
        return Err(Error::msg(match finish_message {
            Some(msg) => format!(
                "Il servizio ha rifiutato la richiesta ({reason}): {}",
                msg.trim()
            ),
            None => format!("Il servizio ha rifiutato la richiesta ({reason})."),
        }));
    }

    if !texts.is_empty() {
        return Err(Error::msg(format!(
            "Il servizio non ha restituito un'immagine: {}",
            texts.join(" ")
        )));
    }

    Err(Error::msg(
        "Il servizio non ha restituito nessuna immagine.",
    ))
}

/// Errore HTTP di un servizio cloud per immagini o video: mantiene il messaggio
/// del servizio (compresi i rifiuti dei filtri sui contenuti).
pub(crate) async fn cloud_image_http_error(response: reqwest::Response) -> Error {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if let Ok(value) = serde_json::from_str::<Value>(&body) {
        let code = value
            .pointer("/error/code")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if (code.contains("content_policy")
            || code.contains("moderation")
            || code.contains("safety"))
            && !message.is_empty()
        {
            return Error::msg(format!(
                "Il servizio ha rifiutato la richiesta: {}",
                message.trim_end_matches('.')
            ));
        }
    }
    let hint = match status.as_u16() {
        401 | 403 => " Controlla la chiave API.",
        429 => " Troppe richieste o credito esaurito: riprova più tardi.",
        404 if body.to_ascii_lowercase().contains("model") => {
            " Il modello potrebbe non essere più disponibile: aggiorna l'elenco dei modelli o scegline un altro."
        }
        _ => "",
    };
    let message = chat::error_message(&body);
    Error::msg(format!(
        "Il servizio ha risposto con un errore ({status}): {}.{hint}",
        message.trim().trim_end_matches('.')
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_png() -> Vec<u8> {
        let img = picture::Rgba {
            width: 2,
            height: 2,
            pixels: [12, 34, 56, 255].repeat(4),
        };
        picture::encode_png(&img).unwrap()
    }

    async fn mock_server(
        responses: Vec<(u16, String)>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, body) in responses {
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
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).await.unwrap();
            }
            seen
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn riconosce_i_servizi_e_normalizza_google() {
        let mk = |url: &str| Provider {
            id: "p".into(),
            name: "P".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: url.into(),
            models: Vec::new(),
        };
        assert_eq!(
            detect_service(&mk("https://api.openai.com/v1")),
            Some(CloudMediaService::OpenAi)
        );
        assert_eq!(
            detect_service(&mk(
                "https://generativelanguage.googleapis.com/v1beta/openai"
            )),
            Some(CloudMediaService::Google)
        );
        assert_eq!(detect_service(&mk("https://openrouter.ai/api/v1")), None);
        assert_eq!(
            google_native_base("https://generativelanguage.googleapis.com/v1beta/openai/"),
            "https://generativelanguage.googleapis.com/v1beta"
        );
        assert_eq!(
            google_native_base("https://generativelanguage.googleapis.com"),
            "https://generativelanguage.googleapis.com/v1beta"
        );
    }

    #[test]
    fn filtra_modelli_immagini_openai_e_google() {
        let openai = parse_openai_image_models(&json!({
            "data": [
                {"id": "gpt-4o"},
                {"id": "gpt-image-2.5-flare"},
                {"id": "gpt-image-2.5-sunburst"},
                {"id": "whisper-1"}
            ]
        }));
        let ids: Vec<&str> = openai.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["gpt-image-2.5-flare", "gpt-image-2.5-sunburst"]);

        let google = parse_google_image_models(&json!({
            "models": [
                {
                    "name": "models/gemini-2.5-flash",
                    "displayName": "Gemini 2.5 Flash",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/gemini-2.5-flash-image",
                    "displayName": "Gemini 2.5 Flash Image",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/gemini-nano-banana-3",
                    "displayName": "Nano Banana 3",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/imagen-3.0-generate-002",
                    "displayName": "Imagen 3",
                    "supportedGenerationMethods": ["predict"]
                }
            ]
        }));
        assert_eq!(google.len(), 2);
        assert_eq!(google[0].id, "gemini-2.5-flash-image");
        assert_eq!(google[1].id, "gemini-nano-banana-3");
        assert_eq!(google[1].name, "Nano Banana 3");
    }

    #[tokio::test]
    async fn openai_crea_e_modifica_con_maschera() {
        let png = sample_png();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        let ok_body = json!({ "data": [{ "b64_json": b64 }] }).to_string();
        let (base, handle) = mock_server(vec![(200, ok_body.clone()), (200, ok_body)]).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let cancel = Cancel::default();

        // 1. Creazione: usa /images/generations con output_format e senza response_format.
        let out = generate(
            &http,
            CloudMediaService::OpenAi,
            &format!("{base}/v1"),
            "sk-test",
            CloudImageCall {
                model: "gpt-image-2.5-flare",
                prompt: "un pino al tramonto",
                count: 1,
                format: Some("1536x1024"),
                quality: Some("high"),
                image_png: None,
                mask_rgba_png: None,
            },
            &cancel,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(out.len(), 1);
        assert!(picture::is_png(&out[0]));

        // 2. Modifica con maschera: usa /images/edits multipart.
        let mask = picture::encode_alpha_mask(&[255, 0, 0, 0], 2, 2).unwrap();
        let out = generate(
            &http,
            CloudMediaService::OpenAi,
            &format!("{base}/v1"),
            "sk-test",
            CloudImageCall {
                model: "gpt-image-2.5-sunburst",
                prompt: "aggiungi una stella",
                count: 1,
                format: Some("auto"),
                quality: Some("medium"),
                image_png: Some(png),
                mask_rgba_png: Some(mask),
            },
            &cancel,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(out.len(), 1);

        let requests = handle.await.unwrap();
        assert!(requests[0].starts_with("POST /v1/images/generations "));
        assert!(requests[0].contains("\"output_format\":\"png\""));
        assert!(!requests[0].contains("response_format"));
        assert!(requests[0].contains("\"size\":\"1536x1024\""));
        assert!(requests[0].contains("\"quality\":\"high\""));

        assert!(requests[1].starts_with("POST /v1/images/edits "));
        assert!(requests[1].contains("multipart/form-data"));
        assert!(requests[1].contains("name=\"mask\""));
        assert!(requests[1].contains("name=\"image\""));
    }

    #[tokio::test]
    async fn openai_mostra_rifiuto_filtri_contenuti() {
        let err_body = json!({
            "error": {
                "code": "content_policy_violation",
                "message": "Your request was rejected as a result of our safety system."
            }
        })
        .to_string();
        let (base, _handle) = mock_server(vec![(400, err_body)]).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let err = generate(
            &http,
            CloudMediaService::OpenAi,
            &format!("{base}/v1"),
            "sk-test",
            CloudImageCall {
                model: "gpt-image-2.5-flare",
                prompt: "test",
                count: 1,
                format: None,
                quality: None,
                image_png: None,
                mask_rgba_png: None,
            },
            &Cancel::default(),
            |_| {},
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(err.contains("rifiutato"), "{err}");
        assert!(err.contains("safety system"), "{err}");
    }

    #[tokio::test]
    async fn google_crea_converte_jpeg_e_segnala_blocchi() {
        let jpeg = include_bytes!("../../tests/data/grigio-16x8.jpg");
        let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
        let ok_body = json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "inlineData": { "mimeType": "image/jpeg", "data": b64 }
                    }]
                },
                "finishReason": "STOP"
            }]
        })
        .to_string();
        let blocked_body = json!({
            "promptFeedback": {
                "blockReason": "SAFETY",
                "blockReasonMessage": "Blocked by safety settings."
            }
        })
        .to_string();
        let (base, handle) = mock_server(vec![(200, ok_body), (200, blocked_body)]).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();

        let mut progress = Vec::new();
        let out = generate(
            &http,
            CloudMediaService::Google,
            &format!("{base}/v1beta/openai"),
            "AIza-test",
            CloudImageCall {
                model: "gemini-nano-banana-3",
                prompt: "cielo stellato",
                count: 1,
                format: Some("16:9"),
                quality: Some("2K"),
                image_png: Some(sample_png()),
                mask_rgba_png: None,
            },
            &Cancel::default(),
            |i| progress.push(i),
        )
        .await
        .unwrap();
        assert_eq!(progress, [1]);
        assert_eq!(out.len(), 1);
        assert!(picture::is_png(&out[0]));
        assert_eq!(picture::size_of(&out[0]).unwrap(), (16, 8));

        let err = generate(
            &http,
            CloudMediaService::Google,
            &format!("{base}/v1beta/openai"),
            "AIza-test",
            CloudImageCall {
                model: "gemini-nano-banana-3",
                prompt: "vietato",
                count: 1,
                format: None,
                quality: None,
                image_png: None,
                mask_rgba_png: None,
            },
            &Cancel::default(),
            |_| {},
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("SAFETY") && err.contains("Blocked by safety"),
            "{err}"
        );

        let requests = handle.await.unwrap();
        assert!(
            requests[0].starts_with("POST /v1beta/models/gemini-nano-banana-3:generateContent ")
        );
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("x-goog-api-key: aiza-test")
        );
        assert!(requests[0].contains("\"aspectRatio\":\"16:9\""));
        assert!(requests[0].contains("\"imageSize\":\"2K\""));
        assert!(requests[0].contains("\"inlineData\""));
    }
}
