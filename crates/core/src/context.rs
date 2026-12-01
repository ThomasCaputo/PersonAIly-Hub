//! Il contesto di un modello locale: quanti token occupa una richiesta e che
//! cosa fare quando la conversazione non ci sta più (ADR 0030).
//!
//! I modelli cloud hanno contesti enormi e rispondono da soli quando li si
//! supera; quelli locali hanno il contesto scelto al caricamento, spesso
//! 8-32 mila token, e una chat lunga lo riempie.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::chat::{self, ChatMessage};
use crate::error::{Error, Result};
use crate::local::SamplingParams;
use crate::tools::ToolDef;

/// Che cosa fare quando la conversazione non entra più nel contesto.
/// Si sceglie per conversazione: dipende da che cosa ci si fa.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ContextPolicy {
    /// Si ferma e lo dice: nulla si perde senza saperlo. Per il lavoro in cui
    /// ogni dettaglio conta (codice, documenti).
    Stop,
    /// Il modello smette di leggere i messaggi più vecchi, a turni interi.
    /// Per le chiacchierate e i giochi di ruolo, dove conta il filo recente.
    #[default]
    DropOldest,
    /// I messaggi più vecchi diventano un riassunto, scritto dal modello
    /// stesso: per le conversazioni lunghe in cui il passato serve ancora.
    Summarize,
}

/// Token stimati per un'immagine: dipende dal modello (256 per Gemma 3,
/// fino a qualche migliaio per Qwen2.5-VL) e `/tokenize` non le conta.
pub(crate) const IMAGE_TOKENS: u64 = 768;

/// Dopo un taglio la conversazione occupa al massimo questa parte del
/// contesto: così il taglio successivo arriva dopo parecchi messaggi, e nel
/// frattempo llama.cpp riusa la cache del prompt invece di rileggerlo tutto.
const FILL_AFTER_CUT: f64 = 0.65;

/// Lunghezza massima del riassunto, in token.
const SUMMARY_MAX_TOKENS: u64 = 1024;

/// Caratteri di un risultato di strumento riportati nel testo da riassumere.
const SUMMARY_TOOL_CHARS: usize = 1500;

/// Quanto contesto tenere libero per la risposta: quella chiesta con
/// "token massimi", altrimenti un ottavo, mai più di metà.
pub(crate) fn reserve(context: u64, max_tokens: Option<u32>) -> u64 {
    let half = context / 2;
    max_tokens
        .map(u64::from)
        .unwrap_or(context / 8)
        .clamp(256.min(half), half)
}

/// I token che la richiesta può occupare prima della risposta.
pub(crate) fn budget(context: u64, sampling: &SamplingParams) -> u64 {
    context.saturating_sub(reserve(context, sampling.max_tokens))
}

/// L'errore quando la conversazione non entra e non si deve tagliare.
/// `available` sono i token a disposizione della richiesta.
pub(crate) fn full_error(used: u64, available: u64) -> Error {
    Error::msg(format!(
        "La conversazione non entra più nel contesto del modello: servono {used} token, \
         ne sono disponibili {available}. Apri una nuova chat, ramifica da un messaggio \
         precedente, scegli un altro comportamento a contesto pieno o ricarica il modello \
         con più contesto."
    ))
}

/// L'errore quando nemmeno l'ultimo turno, da solo, entra.
pub(crate) fn too_big_error(used: u64, available: u64) -> Error {
    Error::msg(format!(
        "L'ultimo messaggio, da solo, non entra nel contesto del modello: servono {used} \
         token, ne sono disponibili {available}. Accorcialo, togli qualche allegato o \
         ricarica il modello con più contesto."
    ))
}

/// La richiesta per `llama-server`: prompt di sistema, conversazione adattata
/// al template, strumenti. È la stessa che si misura e che si invia.
pub(crate) fn local_request(
    chat: &[ChatMessage],
    system: &str,
    limits: crate::gguf::TemplateLimits,
    defs: &[ToolDef],
    sampling: &SamplingParams,
) -> Value {
    let mut all = Vec::with_capacity(chat.len() + 1);
    if !system.is_empty() {
        all.push(ChatMessage::new("system", system));
    }
    all.extend(chat.iter().cloned());
    let all = chat::fit_template(all, limits);
    chat::request_body(&all, defs, sampling, None, chat::Flavor::Llama)
}

/// Caratteri di ciò che non si taglia: prompt di sistema e strumenti.
pub(crate) fn fixed_chars(system: &str, defs: &[ToolDef]) -> usize {
    system.len()
        + defs
            .iter()
            .map(|d| d.name.len() + d.description.len() + d.schema.to_string().len() + 40)
            .sum::<usize>()
}

/// Fa stare nel contesto la richiesta di un giro del ciclo con gli
/// strumenti, dove la conversazione cresce coi risultati. Con
/// [`ContextPolicy::Stop`] dà errore; altrimenti toglie dall'inizio di `chat`
/// i turni più vecchi (solo per questa risposta: il taglio che resta lo
/// decide l'invio). Restituisce la richiesta da inviare e quanti messaggi ha
/// tolto. Se la misura non riesce si invia così com'è: risponderà llama-server.
pub(crate) async fn fit_round(
    http: &reqwest::Client,
    loaded: &crate::local::runtime::LoadedModel,
    chat: &mut Vec<ChatMessage>,
    system: &str,
    defs: &[ToolDef],
    sampling: &SamplingParams,
    policy: ContextPolicy,
) -> Result<(Value, usize)> {
    let budget = budget(u64::from(loaded.params.context_length), sampling);
    let mut body = local_request(chat, system, loaded.template, defs, sampling);
    let mut dropped = 0;
    // Ogni taglio stima i token dei messaggi: di solito ne basta uno.
    for _ in 0..4 {
        let total = match count_tokens(http, loaded.port, &loaded.api_key, &body).await {
            Ok(total) => total,
            Err(e) => {
                crate::log::info(format!("misura del contesto non riuscita: {e}"));
                return Ok((body, dropped));
            }
        };
        if total <= budget {
            return Ok((body, dropped));
        }
        if policy == ContextPolicy::Stop {
            return Err(full_error(total, budget));
        }
        let weights: Vec<Weight> = chat.iter().map(Weight::of).collect();
        let Some(cut) = cut_point(&weights, fixed_chars(system, defs), total, budget) else {
            return Err(too_big_error(total, budget));
        };
        chat.drain(..cut);
        dropped += cut;
        body = local_request(chat, system, loaded.template, defs, sampling);
    }
    Ok((body, dropped))
}

/// Avviso sotto la risposta quando l'app ha tagliato la conversazione.
pub(crate) fn cut_notice(dropped: usize, summarized: bool) -> String {
    if summarized {
        format!(
            "Il contesto era pieno: {dropped} messaggi più vecchi sono stati riassunti, e il \
             modello ora legge il riassunto al loro posto."
        )
    } else {
        format!("Il contesto era pieno: il modello non legge più i {dropped} messaggi più vecchi.")
    }
}

/// I token di una richiesta a `llama-server`, misurati da lui: il template
/// applicato ai messaggi e agli strumenti (`/apply-template`), poi contato
/// (`/tokenize`). Le immagini si stimano.
pub(crate) async fn count_tokens(
    http: &reqwest::Client,
    port: u16,
    api_key: &str,
    body: &Value,
) -> Result<u64> {
    let base = format!("http://127.0.0.1:{port}");
    let post = |path: &str, body: &Value| {
        http.post(format!("{base}{path}"))
            .bearer_auth(api_key)
            .json(body)
            .send()
    };
    let response = post("/apply-template", body).await?;
    if !response.status().is_success() {
        return Err(chat::http_error(response).await);
    }
    let applied: Value = response.json().await?;
    let prompt = applied
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::msg("llama-server non ha restituito il prompt"))?;
    let response = post("/tokenize", &json!({ "content": prompt })).await?;
    if !response.status().is_success() {
        return Err(chat::http_error(response).await);
    }
    let tokens: Value = response.json().await?;
    let count = tokens
        .get("tokens")
        .and_then(Value::as_array)
        .map(|t| t.len() as u64)
        .ok_or_else(|| Error::msg("llama-server non ha contato i token"))?;
    Ok(count + images_in(body) * IMAGE_TOKENS)
}

/// Le immagini nei messaggi di una richiesta.
fn images_in(body: &Value) -> u64 {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("content").and_then(Value::as_array))
        .flatten()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("image_url"))
        .count() as u64
}

/// Di un messaggio, quanto serve per stimarne il peso.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Weight {
    /// Un messaggio dell'utente: lì comincia un turno.
    pub(crate) user: bool,
    pub(crate) chars: usize,
    pub(crate) images: usize,
}

impl Weight {
    pub(crate) fn of(message: &ChatMessage) -> Self {
        Self::new(
            &message.role,
            &message.content,
            message
                .tool_calls
                .iter()
                .map(|c| c.name.len() + c.arguments.to_string().len())
                .sum(),
            message.images.len(),
        )
    }

    pub(crate) fn new(role: &str, content: &str, calls_chars: usize, images: usize) -> Self {
        Self {
            user: role == "user",
            // Ruolo e marcatori del template: una decina di token.
            chars: content.len() + calls_chars + 40,
            images,
        }
    }
}

/// Da quale messaggio far ripartire la conversazione perché, con il resto
/// della richiesta, occupi al massimo [`FILL_AFTER_CUT`] di `budget`.
///
/// `total` è la misura esatta della richiesta intera, `fixed_chars` la
/// lunghezza di ciò che non si taglia (prompt di sistema, strumenti): servono
/// a stimare i token di ogni messaggio. Si taglia solo all'inizio di un turno
/// (un messaggio dell'utente), così chiamate e risultati degli strumenti
/// restano insieme, e mai l'ultimo turno: è la domanda a cui rispondere.
/// `None` se non c'è nulla da togliere.
pub(crate) fn cut_point(
    weights: &[Weight],
    fixed_chars: usize,
    total: u64,
    budget: u64,
) -> Option<usize> {
    let last_turn = weights.iter().rposition(|w| w.user)?;
    let images: u64 = weights.iter().map(|w| w.images as u64).sum();
    let chars: usize = fixed_chars + weights.iter().map(|w| w.chars).sum::<usize>();
    let per_char = total.saturating_sub(images * IMAGE_TOKENS) as f64 / chars.max(1) as f64;
    let target = (budget as f64 * FILL_AFTER_CUT) as u64;

    let mut remaining = total;
    let mut cut = None;
    for (i, w) in weights.iter().enumerate().take(last_turn + 1) {
        if i > 0 && w.user {
            cut = Some(i);
            if remaining <= target {
                break;
            }
        }
        let tokens = (w.chars as f64 * per_char) as u64 + w.images as u64 * IMAGE_TOKENS;
        remaining = remaining.saturating_sub(tokens);
    }
    cut
}

/// Le istruzioni per riassumere la parte vecchia di una conversazione.
const SUMMARY_PROMPT: &str = "Riassumi la parte di conversazione che ti viene data, per \
    permettere di continuarla senza rileggerla. Conserva fatti, nomi, decisioni prese, \
    richieste e preferenze dell'utente, compiti in sospeso e, nei giochi di ruolo, personaggi, \
    luoghi ed eventi. Se c'è un riassunto precedente, integralo: il risultato deve sostituirlo. \
    Scrivi solo il riassunto, in modo compatto, nella lingua della conversazione.";

/// Il prompt di sistema con il riassunto della parte che il modello non
/// legge più.
pub(crate) fn with_summary(system: &str, summary: &str) -> String {
    let block = format!(
        "Riassunto della parte precedente della conversazione, che non hai più davanti:\n{summary}"
    );
    if system.is_empty() {
        block
    } else {
        format!("{system}\n\n{block}")
    }
}

/// I messaggi da riassumere come testo, con il riassunto precedente in cima.
/// `max_chars` lo accorcia, dai messaggi più vecchi, se servisse.
pub(crate) fn transcript(
    previous: Option<&str>,
    messages: &[ChatMessage],
    max_chars: usize,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    for m in messages {
        let label = match m.role.as_str() {
            "user" => "Utente",
            "assistant" => "Assistente",
            "tool" => "Risultato di uno strumento",
            _ => continue,
        };
        let mut text = m.content.clone();
        if m.role == "tool" && text.len() > SUMMARY_TOOL_CHARS {
            let cut: String = text.chars().take(SUMMARY_TOOL_CHARS).collect();
            text = format!("{cut}…");
        }
        for call in &m.tool_calls {
            text.push_str(&format!(
                "\n[usa lo strumento {} con {}]",
                call.name, call.arguments
            ));
        }
        if !m.images.is_empty() {
            text.push_str(&format!("\n[{} immagini allegate]", m.images.len()));
        }
        if !text.trim().is_empty() {
            parts.push(format!("{label}: {}", text.trim()));
        }
    }
    let mut body = parts.join("\n\n");
    if body.len() > max_chars {
        let skip = body.len() - max_chars;
        let start = body
            .char_indices()
            .map(|(i, _)| i)
            .find(|&i| i >= skip)
            .unwrap_or(body.len());
        body = format!("[…]{}", &body[start..]);
    }
    match previous {
        Some(summary) => {
            format!("Riassunto precedente:\n{summary}\n\nConversazione da aggiungere:\n{body}")
        }
        None => format!("Conversazione:\n{body}"),
    }
}

/// Fa scrivere il riassunto al modello locale. `context` è il suo contesto:
/// il testo si accorcia perché richiesta e riassunto ci stiano. Con
/// `remember` chiede anche le cose da ricordare (ADR 0036).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn summarize(
    http: &reqwest::Client,
    port: u16,
    api_key: &str,
    context: u64,
    previous: Option<&str>,
    messages: &[ChatMessage],
    remember: bool,
    cancel: Arc<Notify>,
) -> Result<String> {
    let max_tokens = SUMMARY_MAX_TOKENS.min(context / 4).max(128);
    // Circa tre caratteri per token, tenendo spazio per istruzioni e risposta.
    let room = context.saturating_sub(max_tokens + 512) as usize * 3;
    let sampling = SamplingParams {
        temperature: 0.3,
        max_tokens: Some(max_tokens as u32),
        ..Default::default()
    };
    let request = [
        ChatMessage::new(
            "system",
            if remember {
                format!("{SUMMARY_PROMPT}{}", crate::memory::SUMMARY_MEMORY_IT)
            } else {
                SUMMARY_PROMPT.to_string()
            },
        ),
        ChatMessage::new("user", transcript(previous, messages, room)),
    ];
    let mut body = chat::request_body(&request, &[], &sampling, None, chat::Flavor::Llama);
    // Il riassunto non ha bisogno di ragionare: i modelli che lo sanno
    // spegnere lo spengono, gli altri ignorano l'indicazione.
    body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let outcome = chat::stream_chat(http, &url, Some(api_key), &body, cancel, |_| {}).await?;
    if outcome.cancelled {
        return Err(Error::msg("Interrotto dall'utente."));
    }
    let summary = outcome.text.trim().to_string();
    if summary.is_empty() {
        return Err(Error::msg("Il modello non ha scritto il riassunto."));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(user: bool, chars: usize) -> Weight {
        Weight {
            user,
            chars,
            images: 0,
        }
    }

    #[test]
    fn lo_spazio_per_la_risposta() {
        assert_eq!(reserve(8192, None), 1024);
        assert_eq!(reserve(8192, Some(300)), 300);
        // Mai più di metà del contesto, mai meno di 256 token.
        assert_eq!(reserve(8192, Some(100_000)), 4096);
        assert_eq!(reserve(8192, Some(10)), 256);
        assert_eq!(reserve(300, None), 150);
    }

    #[test]
    fn si_taglia_a_turni_interi_e_mai_l_ultimo() {
        // Tre turni da 1000 caratteri (utente + risposta), un carattere per token.
        let weights = [
            w(true, 500),
            w(false, 500),
            w(true, 500),
            w(false, 500),
            w(true, 500),
            w(false, 500),
        ];
        // Tutto: 3000 token. Con 4000 di budget il 65% è 2600: basta togliere
        // il primo turno.
        assert_eq!(cut_point(&weights, 0, 3000, 4000), Some(2));
        // Con poco budget si tolgono tutti i turni tranne l'ultimo.
        assert_eq!(cut_point(&weights, 0, 3000, 1000), Some(4));
        // Un turno solo: non c'è nulla da togliere.
        assert_eq!(cut_point(&weights[4..], 0, 1000, 500), None);
        // Il prompt di sistema non si toglie, ma pesa: con 1000 caratteri
        // fissi il primo turno non basta più.
        assert_eq!(cut_point(&weights, 1000, 4000, 4000), Some(4));
    }

    #[test]
    fn il_riassunto_tiene_il_precedente_e_si_accorcia() {
        let messages = [
            ChatMessage::new("user", "Mi chiamo Ada"),
            ChatMessage::new("assistant", "Piacere, Ada"),
            ChatMessage::new("tool", "x".repeat(5000)),
        ];
        let text = transcript(Some("Prima: saluti."), &messages, 100_000);
        assert!(text.starts_with("Riassunto precedente:\nPrima: saluti."));
        assert!(text.contains("Utente: Mi chiamo Ada"));
        // I risultati lunghi degli strumenti si accorciano.
        assert!(text.len() < 2000);
        let short = transcript(None, &messages, 50);
        assert!(short.contains("[…]") && !short.contains("Mi chiamo Ada"));
    }

    #[test]
    fn conta_le_immagini_della_richiesta() {
        let body = json!({"messages": [
            {"role": "user", "content": [{"type": "image_url"}, {"type": "text", "text": "a"}]},
            {"role": "assistant", "content": "b"},
        ]});
        assert_eq!(images_in(&body), 1);
    }
}
