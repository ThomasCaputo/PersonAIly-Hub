//! La memoria a lungo termine (ADR 0036): chi legge che cosa, il blocco del
//! prompt, gli strumenti e i comandi dell'interfaccia.

use serde_json::Value;

use crate::memory::{self, GENERAL, Memory};
use crate::*;

/// Quanti ricordi al massimo confrontare per significato in una ricerca.
const SEMANTIC_CANDIDATES: usize = 400;
/// Somiglianza minima perché un ricordo trovato per significato conti.
const SEMANTIC_MIN: f32 = 0.45;

impl Core {
    /// Le memorie che una conversazione legge, nell'ordine del prompt (la
    /// prima è quella in cui scrive); `None` se la memoria è spenta.
    /// `agent` = sessione di un agente: legge solo la memoria generale.
    /// Di base la memoria è accesa per tutti; si spegne per conversazione o agente.
    pub(crate) fn memory_scopes(
        &self,
        conversation_id: i64,
        settings: &ToolSettings,
        agent: bool,
    ) -> Option<Vec<String>> {
        if settings.memory == Some(false)
            || self.store().is_temporary(conversation_id).unwrap_or(true)
        {
            return None;
        }
        if !agent && self.is_companion_conversation(conversation_id) {
            return Some(vec![
                memory::character_scope(&self.active_companion()),
                GENERAL.into(),
            ]);
        }
        Some(vec![GENERAL.into()])
    }

    /// Il blocco "memoria a lungo termine" del prompt di sistema.
    pub(crate) fn memory_prompt(&self, scopes: &[String]) -> String {
        let memories = self.store().memories_for_prompt(scopes).unwrap_or_default();
        let character = (scopes.len() > 1).then(|| {
            companion::manifest(
                &self.data_dir.join(companion::COMPANIONS_DIR),
                &self.active_companion(),
            )
            .map(|m| m.name)
            .unwrap_or_else(|_| "Pino".into())
        });
        memory::prompt_block(&memories, character.as_deref(), self.english_interface())
    }

    /// Esegue uno strumento della memoria. `scopes` sono le memorie che la
    /// conversazione può leggere: fuori da quelle non si scrive né si toglie.
    pub(crate) async fn run_memory_tool(&self, call: &ToolCall, scopes: &[String]) -> ToolOutput {
        let text_arg = |key: &str| {
            call.arguments
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        match call.name.as_str() {
            memory::REMEMBER => {
                let general = matches!(
                    text_arg("scope").trim().to_lowercase().as_str(),
                    "generale" | "general"
                );
                let scope = if general || scopes.len() == 1 {
                    GENERAL.to_string()
                } else {
                    scopes[0].clone()
                };
                match self.store().add_memory(&scope, &text_arg("text"), "model") {
                    Ok(m) => {
                        log::info(format!("memoria: ricordo #{} salvato", m.id));
                        ToolOutput::ok(format!("Ricordato (#{}): {}", m.id, m.text))
                    }
                    Err(e) => ToolOutput::error(e.to_string()),
                }
            }
            memory::FORGET => {
                let Some(id) = call.arguments.get("id").and_then(|v| {
                    v.as_i64().or_else(|| {
                        v.as_str()
                            .and_then(|s| s.trim().trim_start_matches('#').parse().ok())
                    })
                }) else {
                    return ToolOutput::error("Manca il numero del ricordo.");
                };
                let found = self.store().memory(id);
                match found {
                    Ok(m) if scopes.contains(&m.scope) => match self.store().delete_memory(id) {
                        Ok(()) => {
                            log::info(format!("memoria: ricordo #{id} tolto"));
                            ToolOutput::ok(format!("Dimenticato (#{id}): {}", m.text))
                        }
                        Err(e) => ToolOutput::error(e.to_string()),
                    },
                    _ => ToolOutput::error(format!(
                        "Non c'è nessun ricordo #{id} nella tua memoria."
                    )),
                }
            }
            _ => {
                let query = text_arg("query");
                match self.recall(scopes, &query).await {
                    Ok(found) if found.is_empty() => ToolOutput::ok("Nessun ricordo trovato."),
                    Ok(found) => ToolOutput::ok(
                        found
                            .iter()
                            .map(|m| format!("- #{} {}", m.id, m.text))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    Err(e) => ToolOutput::error(e.to_string()),
                }
            }
        }
    }

    /// Cerca per parole e, se il modello di embedding dei documenti è già
    /// caricato, anche per significato. Non lo carica mai da solo.
    async fn recall(&self, scopes: &[String], query: &str) -> Result<Vec<Memory>> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Error::msg("Scrivi che cosa cercare."));
        }
        let mut found = self.store().search_memories(scopes, query)?;
        let embedder_loaded = self.embedder.lock().await.loaded().is_some();
        if embedder_loaded && found.len() < memory::RECALL_LIMIT {
            let candidates: Vec<Memory> = self
                .store()
                .memories_for_prompt(scopes)?
                .into_iter()
                .filter(|m| !found.iter().any(|f| f.id == m.id))
                .take(SEMANTIC_CANDIDATES)
                .collect();
            if !candidates.is_empty() {
                let mut texts = vec![query.to_string()];
                texts.extend(candidates.iter().map(|m| m.text.clone()));
                match self.embed_texts(&texts).await {
                    Ok(vectors) if vectors.len() == texts.len() => {
                        let q = rag::normalized(vectors[0].clone());
                        let mut scored: Vec<(f32, Memory)> = candidates
                            .into_iter()
                            .zip(vectors.into_iter().skip(1))
                            .map(|(m, v)| {
                                let v = rag::normalized(v);
                                (q.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>(), m)
                            })
                            .filter(|(score, _)| *score >= SEMANTIC_MIN)
                            .collect();
                        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
                        found.extend(scored.into_iter().map(|(_, m)| m));
                    }
                    Ok(_) => {}
                    Err(e) => log::error(format!(
                        "memoria: ricerca per significato non riuscita: {e}"
                    )),
                }
            }
        }
        found.truncate(memory::RECALL_LIMIT);
        let ids: Vec<i64> = found.iter().map(|m| m.id).collect();
        self.store().mark_memories_used(&ids)?;
        Ok(found)
    }

    /// Dopo un riassunto: le cose da ricordare si salvano nella memoria in
    /// cui la conversazione scrive. Quelle già presenti si saltano.
    pub(crate) fn save_summary_memories(&self, scope: &str, items: &[String]) {
        for item in items {
            match self.store().add_memory(scope, item, "summary") {
                Ok(m) => log::info(format!("memoria: ricordo #{} dal riassunto", m.id)),
                Err(e) => {
                    log::error(format!("memoria: ricordo dal riassunto non salvato: {e}"));
                    break;
                }
            }
        }
    }

    // ── Interfaccia ─────────────────────────────────────────────────────

    fn checked_scope(scope: &str) -> Result<()> {
        if memory::valid_scope(scope) {
            Ok(())
        } else {
            Err(Error::msg("Memoria sconosciuta."))
        }
    }

    pub fn list_memories(&self, scope: &str) -> Result<Vec<Memory>> {
        Self::checked_scope(scope)?;
        self.store().memories(scope)
    }

    pub fn add_memory(&self, scope: &str, text: &str) -> Result<Memory> {
        Self::checked_scope(scope)?;
        self.store().add_memory(scope, text, "user")
    }

    pub fn update_memory(&self, id: i64, text: &str) -> Result<Memory> {
        self.store().update_memory(id, text)
    }

    pub fn delete_memory(&self, id: i64) -> Result<()> {
        self.store().delete_memory(id)
    }

    pub fn clear_memories(&self, scope: &str) -> Result<usize> {
        Self::checked_scope(scope)?;
        let n = self.store().clear_memories(scope)?;
        log::info(format!("memoria {scope}: {n} ricordi cancellati"));
        Ok(n)
    }
}
