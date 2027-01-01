//! Endpoint `/v1/...` compatibili con OpenAI (VS-1): qualunque programma che
//! sa parlare con OpenAI può usare i modelli dell'app, indicando come
//! indirizzo `http://127.0.0.1:<porta>/v1` e come chiave il token dell'API.
//!
//! Nomi dei modelli: `local` per il modello locale caricato,
//! `<provider>/<modello>` per quelli cloud (l'elenco è in `GET /v1/models`).
//! Queste richieste non finiscono nella cronologia dell'app e gli strumenti
//! indicati dal client li esegue il client.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use app_core::chat::{ChatEvent, ChatMessage, ChatOutcome, Image, NOTICE_TRUNCATED};
use app_core::tools::{Risk, ToolCall, ToolDef};
use app_core::{ApiMediaModelKind, MAX_IMAGES_PER_JOB, ModelRef, SamplingOverrides};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use crate::{
    ApiError, ApiJson, ApiResult, ApiState, Outgoing, on_disconnect, sse_json, sse_stream,
};

/// Nome del modello locale caricato.
pub(crate) const LOCAL_MODEL: &str = "local";

pub(crate) fn routes() -> Router<ApiState> {
    Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/v1/audio/speech", post(speech))
        .route("/v1/images/generations", post(images_generations))
        .route("/v1/images/edits", post(images_edits))
}

// ── Sintesi vocale (ADR 0039) ───────────────────────────────────────────

#[derive(Deserialize)]
struct SpeechRequest {
    input: String,
    /// L'id o il nome di una voce dell'app (`GET /api/voices`); `auto`, i
    /// nomi delle voci di OpenAI o niente = la voce della lingua del testo.
    #[serde(default)]
    voice: Option<String>,
    #[serde(default)]
    response_format: Option<String>,
    #[serde(default)]
    speed: Option<f32>,
    /// Si accetta e si ignora: la voce la decide `voice`.
    #[serde(default)]
    #[allow(dead_code)]
    model: Option<String>,
}

/// Il testo in un file audio, con le voci dell'app. Il lavoro passa dalla
/// coda della pagina Sintesi vocale; se il client chiude, si ferma.
async fn speech(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<SpeechRequest>,
) -> ApiResult<Response> {
    use app_core::voice::encode::AudioFormat;
    let format = match request
        .response_format
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        None | Some("mp3") => AudioFormat::Mp3,
        Some("wav") => AudioFormat::Wav,
        Some(other) => {
            return Err(ApiError::bad_request(format!(
                "response_format \"{other}\" non disponibile: usa \"mp3\" o \"wav\"."
            )));
        }
    };
    if request.input.trim().is_empty() {
        return Err(ApiError::bad_request("input è vuoto."));
    }
    let audio = state
        .core
        .speech_to_bytes(
            &request.input,
            request.voice.as_deref(),
            format,
            request.speed,
        )
        .await?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, audio.format.mime())],
        audio.bytes,
    )
        .into_response())
}

// ── Immagini (ADR 0040) ─────────────────────────────────────────────────

#[derive(Deserialize)]
struct ImageGenerationRequest {
    prompt: String,
    /// L'id di un modello locale della pagina (`GET /api/media/models`), oppure
    /// `auto` (o omesso) per quello scelto nelle impostazioni.
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    response_format: Option<String>,
    #[serde(default)]
    seed: Option<i64>,
    #[serde(default)]
    negative_prompt: Option<String>,
}

#[derive(Deserialize)]
struct ImageEditJsonRequest {
    prompt: String,
    /// Immagine PNG o JPEG in base64 (o data URL `data:image/...;base64,...`).
    image: String,
    #[serde(default)]
    mask: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    response_format: Option<String>,
}

fn check_image_response_format(fmt: Option<&str>) -> ApiResult<()> {
    match fmt.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        None | Some("") | Some("b64_json") => Ok(()),
        Some(other) => Err(ApiError::bad_request(format!(
            "response_format \"{other}\" non disponibile: usa \"b64_json\"."
        ))),
    }
}

fn check_image_count(n: Option<u32>) -> ApiResult<u32> {
    match n {
        None => Ok(1),
        Some(v) if (1..=MAX_IMAGES_PER_JOB).contains(&v) => Ok(v),
        Some(_) => Err(ApiError::bad_request(format!(
            "n deve essere compreso tra 1 e {MAX_IMAGES_PER_JOB}."
        ))),
    }
}

fn check_api_media_model(core: &app_core::Core, model: Option<&str>) -> ApiResult<()> {
    match core.classify_api_media_model(model) {
        ApiMediaModelKind::Auto | ApiMediaModelKind::Local(_) => Ok(()),
        ApiMediaModelKind::Cloud => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Dall'API locale si usano solo i modelli locali: i servizi cloud non sono disponibili via API.",
        )),
        ApiMediaModelKind::Unknown => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!(
                "Modello di immagini sconosciuto: \"{}\". Usa \"auto\" oppure un id da GET /api/media/models.",
                model.unwrap_or("")
            ),
        )),
    }
}

fn images_response(images: Vec<Vec<u8>>) -> Json<Value> {
    let data: Vec<Value> = images
        .into_iter()
        .map(|png| {
            json!({
                "b64_json": base64::engine::general_purpose::STANDARD.encode(png),
            })
        })
        .collect();
    Json(json!({
        "created": now_secs(),
        "data": data,
    }))
}

/// Crea una o più immagini in locale (`POST /v1/images/generations`). Passa
/// dalla coda di Immagini e video e non finisce nella galleria.
async fn images_generations(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<ImageGenerationRequest>,
) -> ApiResult<Json<Value>> {
    if request.prompt.trim().is_empty() {
        return Err(ApiError::bad_request("prompt è vuoto."));
    }
    check_image_response_format(request.response_format.as_deref())?;
    let count = check_image_count(request.n)?;
    let size = match request.size.as_deref() {
        Some(raw) => app_core::parse_api_size(raw).map_err(ApiError::from)?,
        None => None,
    };
    check_api_media_model(&state.core, request.model.as_deref())?;
    let images = state
        .core
        .api_generate_images(
            request.model.as_deref(),
            &request.prompt,
            count,
            size,
            request.seed,
            request.negative_prompt.as_deref(),
        )
        .await?;
    Ok(images_response(images))
}

/// Modifica un'immagine in locale (`POST /v1/images/edits`). Accetta
/// `multipart/form-data` (come l'API di OpenAI) oppure JSON con base64.
async fn images_edits(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let parsed = if content_type
        .to_ascii_lowercase()
        .starts_with("multipart/form-data")
    {
        parse_multipart_image_edit(content_type, &body)?
    } else if content_type
        .to_ascii_lowercase()
        .starts_with("application/json")
    {
        let req: ImageEditJsonRequest = serde_json::from_slice(&body)
            .map_err(|e| ApiError::bad_request(format!("Corpo JSON non valido: {e}")))?;
        ParsedImageEdit {
            prompt: req.prompt,
            image: decode_base64_or_data_url(&req.image)?,
            mask: match req.mask {
                Some(m) if !m.trim().is_empty() => Some(decode_base64_or_data_url(&m)?),
                _ => None,
            },
            model: req.model,
            n: req.n,
            size: req.size,
            response_format: req.response_format,
        }
    } else {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Content-Type deve essere multipart/form-data (o application/json).",
        ));
    };

    if parsed.prompt.trim().is_empty() {
        return Err(ApiError::bad_request("prompt è vuoto."));
    }
    if parsed.image.is_empty() {
        return Err(ApiError::bad_request("Manca il campo \"image\"."));
    }
    check_image_response_format(parsed.response_format.as_deref())?;
    let count = check_image_count(parsed.n)?;
    let size = match parsed.size.as_deref() {
        Some(raw) => app_core::parse_api_size(raw).map_err(ApiError::from)?,
        None => None,
    };
    check_api_media_model(&state.core, parsed.model.as_deref())?;
    let images = state
        .core
        .api_edit_images(
            parsed.model.as_deref(),
            &parsed.prompt,
            parsed.image,
            parsed.mask,
            count,
            size,
        )
        .await?;
    Ok(images_response(images))
}

struct ParsedImageEdit {
    prompt: String,
    image: Vec<u8>,
    mask: Option<Vec<u8>>,
    model: Option<String>,
    n: Option<u32>,
    size: Option<String>,
    response_format: Option<String>,
}

fn decode_base64_or_data_url(raw: &str) -> ApiResult<Vec<u8>> {
    let trimmed = raw.trim();
    let b64 = if let Some(rest) = trimmed.strip_prefix("data:") {
        rest.split_once(";base64,")
            .map(|(_, data)| data)
            .ok_or_else(|| {
                ApiError::bad_request("Immagine non valida: serve un data URL in base64.")
            })?
    } else {
        trimmed
    };
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|_| ApiError::bad_request("Immagine in base64 non valida."))
}

/// Estrae i campi di `multipart/form-data` secondo RFC 7578.
fn parse_multipart_image_edit(content_type: &str, body: &[u8]) -> ApiResult<ParsedImageEdit> {
    let boundary = multipart_boundary(content_type)
        .ok_or_else(|| ApiError::bad_request("Manca il boundary in Content-Type."))?;
    let parts = split_multipart(body, &boundary)?;
    let mut prompt = String::new();
    let mut image: Option<Vec<u8>> = None;
    let mut mask: Option<Vec<u8>> = None;
    let mut model: Option<String> = None;
    let mut n: Option<u32> = None;
    let mut size: Option<String> = None;
    let mut response_format: Option<String> = None;
    let as_text = |bytes: &[u8]| -> ApiResult<String> {
        String::from_utf8(bytes.to_vec())
            .map_err(|_| ApiError::bad_request("Campo di testo non in UTF-8."))
    };
    for (name, data) in parts {
        match name.as_str() {
            "prompt" => prompt = as_text(&data)?,
            "image" | "image[]" if image.is_none() => image = Some(data),
            "mask" => {
                if !data.is_empty() {
                    mask = Some(data);
                }
            }
            "model" => {
                let s = as_text(&data)?;
                if !s.trim().is_empty() {
                    model = Some(s);
                }
            }
            "n" => {
                let s = as_text(&data)?;
                if !s.trim().is_empty() {
                    n =
                        Some(s.trim().parse::<u32>().map_err(|_| {
                            ApiError::bad_request("n non è un numero intero valido.")
                        })?);
                }
            }
            "size" => {
                let s = as_text(&data)?;
                if !s.trim().is_empty() {
                    size = Some(s);
                }
            }
            "response_format" => {
                let s = as_text(&data)?;
                if !s.trim().is_empty() {
                    response_format = Some(s);
                }
            }
            _ => {}
        }
    }
    Ok(ParsedImageEdit {
        prompt,
        image: image.unwrap_or_default(),
        mask,
        model,
        n,
        size,
        response_format,
    })
}

fn multipart_boundary(content_type: &str) -> Option<String> {
    for param in content_type.split(';').skip(1) {
        let trimmed = param.trim();
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("boundary") {
            let v = value.trim();
            let unquoted = v
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(v);
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn split_multipart(body: &[u8], boundary: &str) -> ApiResult<Vec<(String, Vec<u8>)>> {
    let delimiter = format!("--{boundary}");
    let delim = delimiter.as_bytes();
    let mut parts = Vec::new();
    let mut pos = find_subslice(body, delim, 0)
        .ok_or_else(|| ApiError::bad_request("Corpo multipart non valido."))?;
    loop {
        pos += delim.len();
        if body[pos..].starts_with(b"--") {
            break;
        }
        // Fine riga dopo il boundary.
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        } else if body[pos..].starts_with(b"\n") {
            pos += 1;
        } else {
            return Err(ApiError::bad_request("Corpo multipart non valido."));
        }
        // Intestazioni fino a riga vuota.
        let (header_end, body_start) = if let Some(i) = find_subslice(body, b"\r\n\r\n", pos) {
            (i, i + 4)
        } else if let Some(i) = find_subslice(body, b"\n\n", pos) {
            (i, i + 2)
        } else {
            return Err(ApiError::bad_request(
                "Intestazioni di una parte multipart non valide.",
            ));
        };
        let next = find_subslice(body, delim, body_start)
            .ok_or_else(|| ApiError::bad_request("Boundary finale multipart mancante."))?;
        let mut data_end = next;
        if data_end >= body_start + 2 && &body[data_end - 2..data_end] == b"\r\n" {
            data_end -= 2;
        } else if data_end > body_start && body[data_end - 1] == b'\n' {
            data_end -= 1;
        }
        let header_text = std::str::from_utf8(&body[pos..header_end])
            .map_err(|_| ApiError::bad_request("Intestazione multipart non valida."))?;
        if let Some(name) = part_field_name(header_text) {
            parts.push((name, body[body_start..data_end].to_vec()));
        }
        pos = next;
    }
    Ok(parts)
}

fn find_subslice(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from + needle.len() > haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
}

fn part_field_name(headers: &str) -> Option<String> {
    for line in headers.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("content-disposition") {
            continue;
        }
        for param in value.split(';').skip(1) {
            let trimmed = param.trim();
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            if k.trim().eq_ignore_ascii_case("name") {
                let v = v.trim();
                let unquoted = v
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(v);
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ── Modelli ─────────────────────────────────────────────────────────────

async fn models(State(state): State<ApiState>) -> ApiResult<Json<Value>> {
    let status = state.core.status().await;
    let core = state.core.clone();
    let providers = tokio::task::spawn_blocking(move || core.providers())
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;

    let mut data = Vec::new();
    // `local` è il principale; ogni modello caricato ha anche il suo nome.
    if let Some(loaded) = &status.loaded {
        data.push(json!({
            "id": LOCAL_MODEL,
            "object": "model",
            "created": 0,
            "owned_by": "local",
            "name": loaded.model_name,
        }));
    }
    for entry in &status.models {
        data.push(json!({
            "id": format!("{LOCAL_MODEL}/{}", app_core::model_file_name(&entry.model.model_path)),
            "object": "model",
            "created": 0,
            "owned_by": "local",
            "name": entry.model.model_name,
        }));
    }
    for info in providers.iter().filter(|p| p.has_key) {
        for model in &info.provider.models {
            data.push(json!({
                "id": format!("{}/{}", info.provider.id, model.id),
                "object": "model",
                "created": 0,
                "owned_by": info.provider.name,
                "name": if model.name.is_empty() { &model.id } else { &model.name },
            }));
        }
    }
    Ok(Json(json!({ "object": "list", "data": data })))
}

/// Dal nome del modello nella richiesta al modello dell'app.
pub(crate) fn parse_model(name: &str) -> Result<ModelRef, String> {
    let name = name.trim();
    if name == LOCAL_MODEL {
        return Ok(ModelRef::Local { path: None });
    }
    // Il nome del file: si cerca fra i modelli caricati con `resolve_local`.
    if let Some(file) = name.strip_prefix("local/") {
        return Ok(ModelRef::Local {
            path: Some(file.to_string()),
        });
    }
    match name.split_once('/') {
        Some((provider, model)) if !provider.is_empty() && !model.is_empty() => {
            Ok(ModelRef::Cloud {
                provider_id: provider.to_string(),
                model: model.to_string(),
            })
        }
        _ => Err(format!(
            "Modello sconosciuto: \"{name}\". Usa \"local\" per il modello locale caricato \
             oppure \"<provider>/<modello>\" come in GET /v1/models."
        )),
    }
}

/// Da `local/<nome del file>` al percorso del modello caricato con quel nome.
fn resolve_local(
    model: ModelRef,
    loaded: &[app_core::local::runtime::LoadedModel],
) -> Result<ModelRef, String> {
    let ModelRef::Local { path: Some(name) } = &model else {
        return Ok(model);
    };
    loaded
        .iter()
        .find(|m| app_core::model_file_name(&m.model_path).eq_ignore_ascii_case(name))
        .map(|m| ModelRef::Local {
            path: Some(m.model_path.clone()),
        })
        .ok_or_else(|| {
            format!(
                "Il modello locale \"{name}\" non è caricato: i modelli caricati sono in GET /v1/models."
            )
        })
}

// ── Richiesta ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct CompletionRequest {
    model: String,
    messages: Vec<InMessage>,
    #[serde(default)]
    stream: bool,
    stream_options: Option<StreamOptions>,
    temperature: Option<f32>,
    top_p: Option<f32>,
    max_tokens: Option<u32>,
    max_completion_tokens: Option<u32>,
    seed: Option<i64>,
    stop: Option<Stop>,
    #[serde(default)]
    tools: Vec<InTool>,
}

#[derive(Debug, Deserialize)]
struct StreamOptions {
    #[serde(default)]
    include_usage: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Stop {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Deserialize)]
struct InMessage {
    role: String,
    #[serde(default)]
    content: Option<Content>,
    #[serde(default)]
    tool_calls: Vec<InToolCall>,
    tool_call_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Debug, Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    image_url: Option<ImageUrl>,
}

#[derive(Debug, Deserialize)]
struct ImageUrl {
    url: String,
}

#[derive(Debug, Deserialize)]
struct InToolCall {
    id: String,
    function: InFunctionCall,
}

#[derive(Debug, Deserialize)]
struct InFunctionCall {
    name: String,
    #[serde(default)]
    arguments: String,
}

#[derive(Debug, Deserialize)]
struct InTool {
    function: InToolFunction,
}

#[derive(Debug, Deserialize)]
struct InToolFunction {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Value,
}

/// Un'immagine in forma `data:image/png;base64,...`. Gli indirizzi web non
/// si scaricano: il nucleo non va su internet per conto del client.
fn image_from_url(url: &str) -> Result<Image, String> {
    let rest = url
        .strip_prefix("data:")
        .ok_or("Le immagini vanno inviate come data URL in base64, non come indirizzo web.")?;
    let (media_type, data) = rest
        .split_once(";base64,")
        .ok_or("Immagine non valida: serve un data URL in base64.")?;
    Ok(Image {
        media_type: media_type.to_string(),
        data: data.to_string(),
    })
}

fn to_chat_messages(messages: Vec<InMessage>) -> Result<Vec<ChatMessage>, String> {
    messages
        .into_iter()
        .map(|m| {
            let role = match m.role.as_str() {
                // I modelli recenti di OpenAI chiamano così le istruzioni di sistema.
                "developer" => "system",
                "system" | "user" | "assistant" | "tool" => m.role.as_str(),
                other => return Err(format!("Ruolo del messaggio sconosciuto: \"{other}\".")),
            }
            .to_string();
            let mut text = String::new();
            let mut images = Vec::new();
            match m.content {
                None => {}
                Some(Content::Text(t)) => text = t,
                Some(Content::Parts(parts)) => {
                    for part in parts {
                        match (part.kind.as_str(), part.text, part.image_url) {
                            ("text", Some(t), _) => {
                                if !text.is_empty() {
                                    text.push('\n');
                                }
                                text.push_str(&t);
                            }
                            ("image_url", _, Some(image)) => {
                                images.push(image_from_url(&image.url)?)
                            }
                            (kind, _, _) => {
                                return Err(format!(
                                    "Parte del messaggio non gestita: \"{kind}\"."
                                ));
                            }
                        }
                    }
                }
            }
            let tool_calls = m
                .tool_calls
                .into_iter()
                .map(|call| ToolCall {
                    id: call.id,
                    name: call.function.name,
                    arguments: serde_json::from_str(&call.function.arguments)
                        .unwrap_or(Value::String(call.function.arguments)),
                })
                .collect();
            Ok(ChatMessage {
                role,
                content: text,
                tool_calls,
                tool_call_id: m.tool_call_id,
                images,
                ..Default::default()
            })
        })
        .collect()
}

fn to_tool_defs(tools: Vec<InTool>) -> Vec<ToolDef> {
    tools
        .into_iter()
        .map(|tool| ToolDef {
            name: Cow::Owned(tool.function.name),
            description: Cow::Owned(tool.function.description),
            schema: if tool.function.parameters.is_object() {
                tool.function.parameters
            } else {
                json!({ "type": "object", "properties": {} })
            },
            // Li esegue il client: la classe di rischio qui non decide nulla.
            risk: Risk::Read,
        })
        .collect()
}

// ── Risposta ────────────────────────────────────────────────────────────

fn finish_reason(outcome: &ChatOutcome) -> &'static str {
    if !outcome.tool_calls.is_empty() {
        "tool_calls"
    } else if outcome.notice.as_deref() == Some(NOTICE_TRUNCATED) {
        "length"
    } else if outcome.notice.is_some() {
        "content_filter"
    } else {
        "stop"
    }
}

fn tool_calls_json(calls: &[ToolCall], with_index: bool) -> Vec<Value> {
    calls
        .iter()
        .enumerate()
        .map(|(i, call)| {
            let arguments = match &call.arguments {
                Value::String(raw) => raw.clone(),
                other => other.to_string(),
            };
            let mut value = json!({
                "id": call.id,
                "type": "function",
                "function": { "name": call.name, "arguments": arguments },
            });
            if with_index {
                value["index"] = json!(i);
            }
            value
        })
        .collect()
}

fn usage_json(outcome: &ChatOutcome) -> Value {
    let prompt = outcome.stats.prompt_tokens.unwrap_or(0);
    let completion = outcome.stats.completion_tokens.unwrap_or(0);
    json!({
        "prompt_tokens": prompt,
        "completion_tokens": completion,
        "total_tokens": prompt + completion,
    })
}

fn completion_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("chatcmpl-{nanos:x}")
}

async fn chat_completions(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CompletionRequest>,
) -> ApiResult<Response> {
    let model = parse_model(&request.model)
        .and_then(|m| resolve_local(m, &state.core.loaded_models()))
        .map_err(|e| ApiError::new(StatusCode::NOT_FOUND, e))?;
    let messages = to_chat_messages(request.messages).map_err(ApiError::bad_request)?;
    let tools = to_tool_defs(request.tools);
    let overrides = SamplingOverrides {
        temperature: request.temperature,
        top_p: request.top_p,
        max_tokens: request.max_completion_tokens.or(request.max_tokens),
        seed: request.seed,
        stop: request.stop.map(|stop| match stop {
            Stop::One(s) => vec![s],
            Stop::Many(v) => v,
        }),
    };
    // Si verifica subito che il modello sia raggiungibile: l'errore arriva
    // come risposta HTTP anche quando si chiede lo streaming.
    {
        let model = model.clone();
        crate::api::blocking(&state.core, move |core| core.preset_for(&model)).await?;
    }

    let id = completion_id();
    let created = now_secs();
    let name = request.model.clone();

    if !request.stream {
        let outcome = state
            .core
            .complete(
                &model,
                &messages,
                &tools,
                &overrides,
                Arc::new(Notify::new()),
                |_| {},
            )
            .await?;
        let mut message = json!({ "role": "assistant", "content": outcome.text });
        if !outcome.tool_calls.is_empty() {
            message["tool_calls"] = json!(tool_calls_json(&outcome.tool_calls, false));
        }
        let body = json!({
            "id": id,
            "object": "chat.completion",
            "created": created,
            "model": name,
            "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason(&outcome) }],
            "usage": usage_json(&outcome),
        });
        return Ok(Json(body).into_response());
    }

    let include_usage = request.stream_options.is_some_and(|o| o.include_usage);
    let chunk = {
        let (id, name) = (id.clone(), name.clone());
        move |delta: Value, finish: Option<&str>| -> Event {
            sse_json(
                None,
                &json!({
                    "id": id,
                    "object": "chat.completion.chunk",
                    "created": created,
                    "model": name,
                    "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
                }),
            )
        }
    };

    let (tx, rx) = mpsc::unbounded_channel::<Outgoing>();
    let cancel = Arc::new(Notify::new());
    let watcher = {
        let cancel = cancel.clone();
        on_disconnect(&tx, move || cancel.notify_one())
    };
    let core = state.core.clone();
    tokio::spawn(async move {
        let send = |event: Event| {
            let _ = tx.send(Outgoing { event, last: false });
        };
        send(chunk(json!({ "role": "assistant", "content": "" }), None));
        let result = core
            .complete(
                &model,
                &messages,
                &tools,
                &overrides,
                cancel,
                |event| match event {
                    ChatEvent::Text(text) => send(chunk(json!({ "content": text }), None)),
                    ChatEvent::Reasoning(text) => {
                        send(chunk(json!({ "reasoning_content": text }), None))
                    }
                    ChatEvent::Saved
                    | ChatEvent::ToolRequest { .. }
                    | ChatEvent::ModelSwitch { .. }
                    | ChatEvent::Media { .. } => {}
                },
            )
            .await;
        watcher.abort();
        match result {
            Ok(outcome) => {
                if !outcome.tool_calls.is_empty() {
                    send(chunk(
                        json!({ "tool_calls": tool_calls_json(&outcome.tool_calls, true) }),
                        None,
                    ));
                }
                send(chunk(json!({}), Some(finish_reason(&outcome))));
                if include_usage {
                    send(sse_json(
                        None,
                        &json!({
                            "id": id,
                            "object": "chat.completion.chunk",
                            "created": created,
                            "model": name,
                            "choices": [],
                            "usage": usage_json(&outcome),
                        }),
                    ));
                }
            }
            Err(e) => send(sse_json(
                None,
                &json!({ "error": { "message": e.to_string(), "type": "server_error" } }),
            )),
        }
        let _ = tx.send(Outgoing {
            event: Event::default().data("[DONE]"),
            last: true,
        });
    });
    Ok(Sse::new(sse_stream(rx))
        .keep_alive(KeepAlive::default())
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_names() {
        assert_eq!(parse_model("local"), Ok(ModelRef::Local { path: None }));
        assert_eq!(
            parse_model("local/qwen"),
            Ok(ModelRef::Local {
                path: Some("qwen".into())
            })
        );
        // Un nome che non corrisponde a nessun modello caricato non usa il principale.
        assert!(resolve_local(parse_model("local/qwen").unwrap(), &[]).is_err());
        assert_eq!(
            resolve_local(ModelRef::Local { path: None }, &[]),
            Ok(ModelRef::Local { path: None })
        );
        assert_eq!(
            parse_model("openrouter-1a/anthropic/claude"),
            Ok(ModelRef::Cloud {
                provider_id: "openrouter-1a".into(),
                model: "anthropic/claude".into()
            })
        );
        assert!(parse_model("gpt-4o").is_err());
        assert!(parse_model("/x").is_err());
    }

    #[test]
    fn messages_from_openai_format() {
        let request: CompletionRequest = serde_json::from_value(json!({
            "model": "local",
            "messages": [
                { "role": "developer", "content": "Sii breve." },
                { "role": "user", "content": [
                    { "type": "text", "text": "Ciao" },
                    { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
                ]},
                { "role": "assistant", "content": null, "tool_calls": [
                    { "id": "c1", "type": "function", "function": { "name": "f", "arguments": "{\"a\":1}" } }
                ]},
                { "role": "tool", "tool_call_id": "c1", "content": "42" }
            ],
            "stop": "FINE"
        }))
        .unwrap();
        let messages = to_chat_messages(request.messages).unwrap();
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[1].content, "Ciao");
        assert_eq!(messages[1].images[0].media_type, "image/png");
        assert_eq!(messages[2].tool_calls[0].arguments, json!({ "a": 1 }));
        assert_eq!(messages[3].tool_call_id.as_deref(), Some("c1"));
        assert!(matches!(request.stop, Some(Stop::One(_))));
    }

    #[test]
    fn web_images_are_refused() {
        assert!(image_from_url("https://example.com/a.png").is_err());
    }

    #[test]
    fn multipart_image_edit_parses_fields_and_binary() {
        let png_bytes: &[u8] = b"\x89PNG\r\n\x1a\nfake--bytes\r\nend";
        let mut body = Vec::new();
        body.extend_from_slice(
            b"--bound123\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\nrendila notturna\r\n",
        );
        body.extend_from_slice(
            b"--bound123\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nauto\r\n",
        );
        body.extend_from_slice(
            b"--bound123\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\n2\r\n",
        );
        body.extend_from_slice(
            b"--bound123\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\n512x512\r\n",
        );
        body.extend_from_slice(
            b"--bound123\r\nContent-Disposition: form-data; name=\"image\"; filename=\"foto.png\"\r\nContent-Type: image/png\r\n\r\n",
        );
        body.extend_from_slice(png_bytes);
        body.extend_from_slice(b"\r\n--bound123--\r\n");

        let parsed =
            parse_multipart_image_edit("multipart/form-data; boundary=\"bound123\"", &body)
                .unwrap();
        assert_eq!(parsed.prompt, "rendila notturna");
        assert_eq!(parsed.model.as_deref(), Some("auto"));
        assert_eq!(parsed.n, Some(2));
        assert_eq!(parsed.size.as_deref(), Some("512x512"));
        assert_eq!(parsed.image, png_bytes);
        assert!(parsed.mask.is_none());
    }
}
