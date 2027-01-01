//! Il ciclo modello → strumenti → modello, con conferme e registro delle azioni.

use super::{companion_initiative, companion_screen};
use crate::*;

/// Numera le richieste di conferma: l'identificatore di una chiamata lo sceglie
/// il modello (o, se manca, l'app: `call_0`, `call_1`…) e si ripete da un giro
/// all'altro. Senza questo numero una risposta arrivata tardi a una vecchia
/// richiesta potrebbe approvare una chiamata diversa con lo stesso nome.
static APPROVAL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Gli indirizzi che il modello può aprire senza conferma anche mentre vede i
/// file: quelli scritti dall'utente e quelli trovati da una ricerca.
pub(crate) fn known_urls(chat: &[ChatMessage]) -> Vec<String> {
    let searches: HashSet<&str> = chat
        .iter()
        .flat_map(|m| &m.tool_calls)
        .filter(|call| call.name == tools::SEARCH_TOOL)
        .map(|call| call.id.as_str())
        .collect();
    chat.iter()
        .filter(|m| {
            // Il testo di una schermata non l'ha scritto l'utente.
            (m.role == "user"
                && !companion_screen::is_screen_text(&m.content)
                && !companion_initiative::is_occasion_text(&m.content))
                || (m.role == "tool"
                    && m.tool_call_id
                        .as_deref()
                        .is_some_and(|id| searches.contains(id)))
        })
        .flat_map(|m| tools::urls_in(&m.content))
        .collect()
}

/// Annota un "Consenti sempre". Con `only_this` (strumenti MCP, indirizzi
/// scritti dal modello, deleghe) vale solo per quello strumento; per gli
/// strumenti dell'app alza il livello della conversazione.
///
/// Una delega è un'esecuzione, ma consentirla sempre non deve aprire anche il
/// terminale e il resto: per questo non passa dal livello.
pub(crate) fn remember_always(
    settings: &mut ToolSettings,
    name: &str,
    risk: Risk,
    only_this: bool,
) {
    if only_this {
        if !settings.allowed_tools.iter().any(|t| t == name) {
            settings.allowed_tools.push(name.to_string());
        }
    } else {
        settings.permission = match risk {
            Risk::Execute => PermissionLevel::All,
            _ => settings.permission.max_with(PermissionLevel::Edits),
        };
    }
}

/// Descrizione breve di una chiamata, per la conferma e il registro.
pub(crate) fn summary_of(run: &RunScope<'_>, call: &ToolCall) -> String {
    if call.name == companion_screen::RESUME_SCREEN {
        return "Riprendere a guardare lo schermo".to_string();
    }
    if call.name == rag::DOCUMENTS_TOOL {
        let query = call
            .arguments
            .get("query")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("?");
        return format!("Cercare nei documenti: {query}");
    }
    if call.name == skills::LOAD_SKILL || call.name == skills::READ_SKILL_FILE {
        return skills::summary(&call.name, &call.arguments);
    }
    if call.name == agents::DELEGATE_TOOL {
        let get = |key: &str| {
            call.arguments
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?")
        };
        return format!("Affidare a {}: {}", get("agent"), get("task"));
    }
    run.mcp
        .and_then(|set| set.summary(&call.name))
        .unwrap_or_else(|| tools::summary(call))
}

/// Cosa riceve il modello quando uno strumento chiederebbe conferma in una
/// sessione senza sorveglianza.
pub(crate) const UNATTENDED_REFUSAL: &str = "Azione non disponibile in un'esecuzione \
    pianificata: chiederebbe una conferma e nessuno può darla. Non riprovarla: fai ciò che \
    puoi senza, e nel resoconto finale scrivi cosa non hai potuto fare e perché.";

/// Deleghe al massimo in un turno: una protezione contro un modello che si
/// incastra a ripetere la chiamata, non un limite di memoria (ADR 0029).
pub(crate) const MAX_PARALLEL_DELEGATIONS: usize = 8;

/// Come decidere se uno strumento può partire (vedi `Core::authorize`).
#[derive(Clone, Copy)]
struct Permission {
    risk: Risk,
    /// Indirizzo inventato dal modello mentre vede i file: si chiede sempre.
    guarded: bool,
    /// Strumento MCP in chat: si chiede anche con "Consenti tutto".
    mcp_in_chat: bool,
    /// "Consenti sempre" già dato a questo strumento.
    allowed_always: bool,
    /// "Consenti sempre" varrà solo per questo strumento.
    only_this: bool,
    /// Si chiede sempre, e "Consenti sempre" vale una volta sola: riprendere
    /// a guardare lo schermo deve deciderlo l'utente ogni volta (ADR 0033).
    always_ask: bool,
}

/// Aspetta tutti i futuri insieme e ne restituisce i risultati in ordine.
async fn join_all<'a, T>(
    mut futures: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>>,
) -> Vec<T> {
    let mut results: Vec<Option<T>> = futures.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (future, result) in futures.iter_mut().zip(results.iter_mut()) {
            if result.is_none() {
                match future.as_mut().poll(cx) {
                    std::task::Poll::Ready(value) => *result = Some(value),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    results.into_iter().flatten().collect()
}

/// Esito di una chiamata a uno strumento.
pub(crate) struct CallResult {
    /// `None` se l'utente ha interrotto nel frattempo.
    pub(crate) output: Option<ToolOutput>,
    /// Come è stata decisa, per il registro: `auto`, `user`, `denied`,
    /// `refused`, `unattended` (rifiutata perché nessuno poteva confermare).
    pub(crate) approval: &'static str,
}

impl Core {
    /// Risposta dell'utente a una richiesta di conferma ([`ChatEvent::ToolRequest`]).
    pub fn answer_tool_request(&self, id: &str, approval: Approval) {
        let waiting = self
            .approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if let Some(sender) = waiting {
            // Se nessuno aspetta più (risposta interrotta) non c'è nulla da fare.
            let _ = sender.send(approval);
        }
        // Una sessione che aspettava questa conferma torna al lavoro.
        for live in self.live_sessions() {
            let mut state = live.state();
            if state.request.as_ref().is_some_and(|r| r.id == id) {
                state.request = None;
                state.status = Some(SessionStatus::Running);
            }
        }
    }

    /// Esegue una chiamata a uno strumento, chiedendo prima conferma
    /// all'utente se il livello di permesso lo richiede.
    pub(crate) async fn run_call(
        &self,
        run: &RunScope<'_>,
        call: &ToolCall,
        settings: &mut ToolSettings,
        folders: &[PathBuf],
        known_urls: &[String],
        on_event: &mut impl FnMut(ChatEvent),
    ) -> CallResult {
        // Uno strumento di un server MCP della sessione.
        let external = run.mcp.filter(|set| set.has(&call.name));
        // Il lavoro affidato a un altro agente.
        let delegation = run
            .delegation
            .filter(|_| call.name == agents::DELEGATE_TOOL);
        // La ricerca nei documenti consultabili.
        let documents = call.name == rag::DOCUMENTS_TOOL && settings.documents;
        // Le skill installate dall'utente (ADR 0023): sola lettura.
        let skill = settings.skills
            && (call.name == skills::LOAD_SKILL || call.name == skills::READ_SKILL_FILE);
        // La vista dello schermo, solo nella conversazione del companion.
        let screen = run.session_id.is_none()
            && companion_screen::SCREEN_TOOLS.contains(&call.name.as_str())
            && self.is_companion_conversation(run.conversation_id)
            && self.companion_settings().screen.enabled;
        // La memoria a lungo termine, se la conversazione la usa (ADR 0036).
        let memory_scopes = memory::MEMORY_TOOLS
            .contains(&call.name.as_str())
            .then(|| self.memory_scopes(run.conversation_id, settings, run.session_id.is_some()))
            .flatten();
        // I promemoria del companion: nessun effetto fuori dall'app.
        let remind = run.session_id.is_none()
            && call.name == companion_initiative::REMIND_ME
            && self.is_companion_conversation(run.conversation_id)
            && self.companion_settings().initiative.reminders;
        // Creazione e modifica di immagini (ADR 0040): rischio "modifica" come
        // write_file/create_audio, e sempre conferma se il modello scelto è cloud.
        let media = external.is_none()
            && (call.name == tools::CREATE_IMAGE || call.name == tools::EDIT_IMAGE);
        let risk = if documents || skill || screen || remind || memory_scopes.is_some() {
            Risk::Read
        } else if delegation.is_some() {
            Risk::Execute
        } else if external.is_some() {
            if !call.arguments.is_object() {
                return CallResult {
                    output: Some(ToolOutput::error(
                        "I parametri della chiamata non sono un oggetto JSON valido: riprova.",
                    )),
                    approval: "refused",
                };
            }
            Risk::Execute
        } else if media {
            if let Some(refused) =
                self.precheck_media_tool(run.conversation_id, call, settings, folders)
            {
                return CallResult {
                    output: Some(refused),
                    approval: "refused",
                };
            }
            Risk::Edit
        } else {
            // Una chiamata che fallirebbe comunque non merita di disturbare l'utente.
            if let Some(refused) = tools::precheck(call, settings, folders) {
                return CallResult {
                    output: Some(refused),
                    approval: "refused",
                };
            }
            let Some(risk) = tools::risk_of(&call.name) else {
                return CallResult {
                    output: Some(ToolOutput::error("Strumento sconosciuto.")),
                    approval: "refused",
                };
            };
            risk
        };
        // "Consenti sempre" su uno strumento MCP vale solo per quello strumento.
        let allowed_always = (external.is_some() || delegation.is_some())
            && settings.allowed_tools.contains(&call.name);
        // Un indirizzo inventato dal modello mentre vede i file dell'utente.
        let guarded = external.is_none()
            && self.exfiltration_guard()
            && tools::needs_exfiltration_check(call, settings, folders, known_urls);

        // In chat il livello parla delle cartelle concesse: non copre gli
        // strumenti MCP, che agiscono altrove (ADR 0022).
        let mcp_in_chat = external.is_some() && run.session_id.is_none();
        let only_this = external.is_some() || guarded || delegation.is_some();
        let always_ask = (screen && call.name == companion_screen::RESUME_SCREEN)
            || (media && self.media_tool_is_cloud(call.name == tools::EDIT_IMAGE));
        let approval = match self
            .authorize(
                run,
                call,
                Permission {
                    risk,
                    guarded,
                    mcp_in_chat,
                    allowed_always,
                    only_this,
                    always_ask,
                },
                settings,
                on_event,
            )
            .await
        {
            Ok(approval) => approval,
            Err(refused) => return refused,
        };

        let ctx = ToolContext {
            folders,
            web_http: &self.web_http,
        };
        if let Some(delegation) = delegation {
            let output = self.delegate(run, delegation, call).await;
            return CallResult { output, approval };
        }
        if remind {
            return CallResult {
                output: Some(self.run_remind_tool(call)),
                approval,
            };
        }
        if media {
            let output = self
                .run_media_tool(
                    run.conversation_id,
                    call,
                    settings,
                    folders,
                    run.control.cancel.clone(),
                )
                .await;
            return CallResult { output, approval };
        }
        if call.name == tools::CREATE_AUDIO && external.is_none() {
            let output = tokio::select! {
                output = self.run_create_audio_tool(call, folders) => Some(output),
                _ = run.control.cancel.notified() => None,
            };
            return CallResult { output, approval };
        }
        if let Some(scopes) = &memory_scopes {
            let output = tokio::select! {
                output = self.run_memory_tool(call, scopes) => Some(output),
                _ = run.control.cancel.notified() => None,
            };
            return CallResult { output, approval };
        }
        if screen {
            let output = tokio::select! {
                output = self.run_screen_tool(run.conversation_id, call, run.control.cancel.clone()) => Some(output),
                _ = run.control.cancel.notified() => None,
            };
            return CallResult { output, approval };
        }
        self.run_approved(
            run, call, settings, &ctx, external, skill, documents, approval,
        )
        .await
    }

    /// Decide se uno strumento può partire e, se serve, chiede conferma.
    /// `Ok` con l'esito per il registro, o `Err` con il risultato da dare al
    /// modello (negato, rifiutato, interrotto).
    async fn authorize(
        &self,
        run: &RunScope<'_>,
        call: &ToolCall,
        permission: Permission,
        settings: &mut ToolSettings,
        on_event: &mut impl FnMut(ChatEvent),
    ) -> std::result::Result<&'static str, CallResult> {
        let Permission {
            risk,
            guarded,
            mcp_in_chat,
            allowed_always,
            only_this,
            always_ask,
        } = permission;
        let cancel = &run.control.cancel;
        if guarded
            || always_ask
            || (!allowed_always
                && (mcp_in_chat || tools::decide(settings.permission, risk) == Decision::Ask))
        {
            // Nessuno può confermare: si rifiuta subito invece di aspettare (ADR 0028).
            if run.unattended {
                return Err(CallResult {
                    output: Some(ToolOutput::error(UNATTENDED_REFUSAL)),
                    approval: "unattended",
                });
            }
            let seq = APPROVAL_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let key = format!("{}:{}:{seq}", run.key_prefix, call.id);
            let (sender, receiver) = oneshot::channel();
            self.approvals
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.clone(), sender);
            let mut summary = self.call_summary(run, call);
            if guarded {
                summary.push_str(
                    " — indirizzo scritto dal modello, non da te né da una ricerca: controlla \
                     che non contenga dati dei tuoi file.",
                );
            }
            on_event(ChatEvent::ToolRequest {
                id: key,
                name: call.name.clone(),
                summary,
                arguments: call.arguments.clone(),
            });
            let answer = tokio::select! {
                answer = receiver => answer.unwrap_or(Approval::Deny),
                _ = cancel.notified() => return Err(CallResult { output: None, approval: "interrupted" }),
            };
            match answer {
                Approval::Deny => {
                    return Err(CallResult {
                        output: Some(ToolOutput::error(
                            "L'utente ha negato il permesso per questa azione. Non riprovare: \
                             chiedigli come vuole procedere.",
                        )),
                        approval: "denied",
                    });
                }
                Approval::Once => {}
                Approval::Always if always_ask => {}
                Approval::Always => {
                    // Vale per il resto della conversazione (o della sessione),
                    // anche dopo il riavvio.
                    remember_always(settings, &call.name, risk, only_this);
                    let _ = self.set_conversation_tools(run.conversation_id, settings);
                }
            }
            return Ok("user");
        }
        Ok("auto")
    }

    /// Esegue uno strumento già consentito (non una delega).
    #[allow(clippy::too_many_arguments)]
    async fn run_approved(
        &self,
        run: &RunScope<'_>,
        call: &ToolCall,
        settings: &mut ToolSettings,
        ctx: &ToolContext<'_>,
        external: Option<&mcp::McpSet>,
        skill: bool,
        documents: bool,
        approval: &'static str,
    ) -> CallResult {
        let cancel = &run.control.cancel;
        if skill {
            let output = skills::run(&self.enabled_skills(), &call.name, &call.arguments);
            return CallResult {
                output: Some(output),
                approval,
            };
        }
        if documents {
            let query = call
                .arguments
                .get("query")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let output = if query.trim().is_empty() {
                ToolOutput::error("Manca il parametro \"query\".")
            } else {
                tokio::select! {
                    hits = self.search_documents(query) => match hits {
                        Ok(hits) => ToolOutput::ok(rag::format_hits(&hits)),
                        Err(e) => ToolOutput::error(e.to_string()),
                    },
                    _ = cancel.notified() => return CallResult { output: None, approval },
                }
            };
            return CallResult {
                output: Some(output),
                approval,
            };
        }
        let output = match external {
            Some(set) => tokio::select! {
                output = set.call(&call.name, &call.arguments) => Some(output),
                _ = cancel.notified() => None,
            },
            None => tokio::select! {
                output = tools::run(call, settings, ctx) => Some(output),
                _ = cancel.notified() => None,
            },
        };
        CallResult { output, approval }
    }

    /// Le deleghe di uno stesso turno: le conferme si chiedono una alla volta,
    /// poi le sessioni degli aiutanti lavorano insieme. Restituisce l'esito
    /// per indice della chiamata; quelle senza esito (dopo un'interruzione)
    /// le gestisce il ciclo normale.
    async fn delegate_in_parallel(
        &self,
        run: &RunScope<'_>,
        delegation: &Delegation,
        calls: &[ToolCall],
        indices: &[usize],
        settings: &mut ToolSettings,
        on_event: &mut impl FnMut(ChatEvent),
    ) -> std::collections::HashMap<usize, CallResult> {
        let mut results = std::collections::HashMap::new();
        let mut approved: Vec<(usize, &'static str)> = Vec::new();
        for &index in indices {
            let call = &calls[index];
            if approved.len() >= MAX_PARALLEL_DELEGATIONS {
                results.insert(
                    index,
                    CallResult {
                        output: Some(ToolOutput::error(format!(
                            "Troppe deleghe in un solo turno: al massimo {MAX_PARALLEL_DELEGATIONS} \
                             insieme. Affida il resto quando arrivano i primi resoconti."
                        ))),
                        approval: "refused",
                    },
                );
                continue;
            }
            let permission = Permission {
                risk: Risk::Execute,
                guarded: false,
                mcp_in_chat: false,
                allowed_always: settings.allowed_tools.contains(&call.name),
                only_this: true,
                always_ask: false,
            };
            match self
                .authorize(run, call, permission, settings, &mut *on_event)
                .await
            {
                Ok(approval) => approved.push((index, approval)),
                Err(result) => {
                    let interrupted = result.output.is_none();
                    results.insert(index, result);
                    if interrupted {
                        break;
                    }
                }
            }
        }
        if run.control.is_stopped() {
            return results;
        }
        if approved.len() > 1 {
            log::info(format!("{} deleghe in parallelo", approved.len()));
        }
        let futures = approved
            .iter()
            .map(|&(index, _)| self.delegate(run, delegation, &calls[index]))
            .collect();
        let outputs = join_all(futures).await;
        for ((index, approval), output) in approved.into_iter().zip(outputs) {
            results.insert(index, CallResult { output, approval });
        }
        results
    }

    /// Dimentica le conferme rimaste in sospeso di un ciclo concluso.
    pub(crate) fn forget_approvals(&self, key_prefix: &str) {
        let prefix = format!("{key_prefix}:");
        self.approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| !key.starts_with(&prefix));
    }

    /// La coda di riserva per una risposta di `primary`, senza `primary` stesso.
    fn fallback_queue(
        &self,
        fallback: &Fallback,
        primary: &Target,
    ) -> std::collections::VecDeque<ModelRef> {
        let skip = match primary {
            Target::Cloud(provider, _, id) => Some((provider.id.as_str(), id.as_str())),
            Target::Local(_) => None,
        };
        let models = match fallback {
            Fallback::Off => Vec::new(),
            Fallback::Global => self.fallback_models(),
            Fallback::Own(models) => models.clone(),
        };
        models
            .into_iter()
            .filter(|model| match model {
                ModelRef::Cloud {
                    provider_id,
                    model: id,
                } => skip != Some((provider_id.as_str(), id.as_str())),
                ModelRef::Local { .. } => false,
            })
            .collect()
    }

    /// Il prossimo modello della coda che si può usare. Quelli irraggiungibili
    /// (provider tolto, chiave mancante) si saltano.
    fn next_fallback(&self, queue: &mut std::collections::VecDeque<ModelRef>) -> Option<Target> {
        while let Some(model) = queue.pop_front() {
            match self.target(&model) {
                Ok(target @ Target::Cloud(..)) => return Some(target),
                Ok(Target::Local(_)) => {}
                Err(e) => log::info(format!("modello di riserva saltato: {e}")),
            }
        }
        None
    }

    /// Il ciclo modello → strumenti → modello di una risposta.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn run_rounds(
        &self,
        run: &RunScope<'_>,
        target: &Target,
        mut chat: Vec<ChatMessage>,
        defs: &[ToolDef],
        settings: &mut ToolSettings,
        folders: &[PathBuf],
        system: &str,
        sampling: &SamplingParams,
        on_event: &mut impl FnMut(ChatEvent),
    ) -> Result<SendOutcome> {
        let conversation_id = run.conversation_id;
        let cancel = run.control.cancel.clone();
        let mut last_reply: Option<Message> = None;
        let mut stats = GenerationStats::default();
        let mut notice = None;
        let mut cancelled = false;
        let capped;
        let sampling = match run.step_tokens {
            Some(limit) => {
                let mut s = sampling.clone();
                s.max_tokens = Some(s.max_tokens.map_or(limit, |m| m.min(limit)));
                capped = s;
                &capped
            }
            None => sampling,
        };
        let mut truncated_retries = 0;
        // Se un giro ha dovuto togliere messaggi vecchi per stare nel contesto.
        let mut context_notice: Option<String> = None;
        // Il modello di riserva che ha preso il posto di quello scelto: resta
        // fino alla fine di questa risposta. La coda si legge al primo errore.
        let mut switched: Option<Target> = None;
        let mut fallbacks: Option<std::collections::VecDeque<ModelRef>> = None;

        for round in 1..=run.max_rounds {
            // Una pausa chiesta dall'utente ferma il lavoro qui, tra un passo e l'altro.
            if !run.control.checkpoint().await {
                cancelled = true;
                break;
            }
            let (result, model_name) = match target {
                Target::Local(loaded) => {
                    // Un template senza strumenti non li presenterebbe al
                    // modello: llama.cpp ne scarterebbe le definizioni.
                    let defs = if loaded.template.no_tools { &[] } else { defs };
                    // La richiesta deve stare nel contesto caricato (ADR 0030).
                    let (body, dropped) = context::fit_round(
                        &self.http,
                        loaded,
                        &mut chat,
                        system,
                        defs,
                        sampling,
                        settings.context_policy,
                    )
                    .await?;
                    if dropped > 0 {
                        log::info(format!(
                            "contesto pieno in {}: {dropped} messaggi tolti per questa risposta",
                            run.source
                        ));
                        context_notice = Some(context::cut_notice(dropped, false));
                    }
                    let url = format!("http://127.0.0.1:{}/v1/chat/completions", loaded.port);
                    let result = chat::stream_chat(
                        &self.http,
                        &url,
                        Some(&loaded.api_key),
                        &body,
                        cancel.clone(),
                        &mut *on_event,
                    )
                    .await;
                    self.touch_local_model(&loaded.model_path);
                    (result, loaded.model_name.clone())
                }
                Target::Cloud(..) => loop {
                    self.check_spend(conversation_id)?;
                    let active = switched.as_ref().unwrap_or(target);
                    let Target::Cloud(provider, key, id) = active else {
                        unreachable!("i modelli di riserva sono cloud");
                    };
                    let mut started = false;
                    let result = providers::stream(
                        &self.cloud_http,
                        provider,
                        key,
                        id,
                        &chat,
                        defs,
                        system,
                        sampling,
                        cancel.clone(),
                        |event| {
                            if matches!(event, ChatEvent::Text(_) | ChatEvent::Reasoning(_)) {
                                started = true;
                            }
                            on_event(event)
                        },
                    )
                    .await;
                    let error = match result {
                        Err(error) if !run.control.is_stopped() => error,
                        other => break (other, id.clone()),
                    };
                    let from = id.clone();
                    let queue =
                        fallbacks.get_or_insert_with(|| self.fallback_queue(&run.fallback, target));
                    let Some(next) = self.next_fallback(queue) else {
                        break (Err(error), from);
                    };
                    let Target::Cloud(_, _, to) = &next else {
                        unreachable!("i modelli di riserva sono cloud");
                    };
                    let reason: String = error.to_string().chars().take(300).collect();
                    log::info(format!(
                        "{from} non ha risposto in {}: si passa a {to} ({reason})",
                        run.source
                    ));
                    // Il testo arrivato dal primo modello non vale: l'interfaccia lo scarta.
                    if started {
                        on_event(ChatEvent::Saved);
                    }
                    on_event(ChatEvent::ModelSwitch {
                        from,
                        to: to.clone(),
                        reason,
                    });
                    switched = Some(next);
                },
            };
            let target = switched.as_ref().unwrap_or(target);
            let mut outcome = result?;
            stats = outcome.stats.clone();
            cancelled = outcome.cancelled || run.control.is_stopped();
            // Una risposta troncata o rifiutata può contenere chiamate a metà:
            // i suoi strumenti non si eseguono.
            if outcome.notice.is_some() {
                notice = outcome.notice.take();
                outcome.tool_calls.clear();
            }
            let calls = std::mem::take(&mut outcome.tool_calls);
            // Un agente troncato a metà passo riprova in breve invece di fermarsi.
            let retry = run.step_tokens.is_some()
                && !cancelled
                && notice.as_deref() == Some(chat::NOTICE_TRUNCATED)
                && truncated_retries < MAX_TRUNCATED_RETRIES
                && round < run.max_rounds;

            if !outcome.text.is_empty() || !calls.is_empty() {
                // Il costo si stima solo per i modelli cloud di cui si conosce il prezzo.
                let cost_usd = match target {
                    Target::Cloud(provider, _, id) => {
                        provider.model(id).and_then(|m| m.cost_with_cache(&stats))
                    }
                    Target::Local(_) => None,
                };
                // Una risposta interrotta lo ricorda: la chat e l'esportazione lo dicono.
                let tool = (!calls.is_empty() || cancelled).then(|| ToolData {
                    calls: calls.clone(),
                    interrupted: cancelled,
                    ..Default::default()
                });
                let store = self.store();
                let message = store.add_message_with(
                    conversation_id,
                    "assistant",
                    &outcome.text,
                    Some(&model_name),
                    tool.as_ref(),
                    &[],
                )?;
                last_reply = Some(store.set_message_usage(
                    message.id,
                    stats.prompt_tokens,
                    stats.completion_tokens,
                    cost_usd,
                )?);
            }
            if retry {
                truncated_retries += 1;
                notice = None;
                log::info(format!(
                    "passo troncato in {}: si riprova ({truncated_retries})",
                    run.source
                ));
                on_event(ChatEvent::Saved);
                if !outcome.text.is_empty() {
                    chat.push(ChatMessage::new("assistant", outcome.text));
                }
                chat.push(ChatMessage::new("user", NUDGE_TRUNCATED));
                continue;
            }
            truncated_retries = 0;
            if calls.is_empty() || cancelled {
                break;
            }
            if round == run.max_rounds {
                notice = Some(run.limit_notice.clone());
                // Le chiamate di quest'ultima risposta restano senza seguito:
                // ricevono comunque un risultato, per la coerenza della cronologia.
                for call in &calls {
                    self.save_tool_result(
                        conversation_id,
                        call,
                        &ToolOutput::error("Non eseguito: raggiunto il limite di passi."),
                    )?;
                }
                break;
            }

            on_event(ChatEvent::Saved);
            chat.push(ChatMessage {
                tool_calls: calls.clone(),
                native: outcome.native.take(),
                ..ChatMessage::new("assistant", outcome.text)
            });

            // Più deleghe nello stesso turno lavorano insieme (ADR 0029).
            let mut parallel = std::collections::HashMap::new();
            if let Some(delegation) = run.delegation {
                let indices: Vec<usize> = calls
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.name == agents::DELEGATE_TOOL)
                    .map(|(i, _)| i)
                    .collect();
                if indices.len() > 1 && run.control.checkpoint().await {
                    parallel = self
                        .delegate_in_parallel(
                            run,
                            delegation,
                            &calls,
                            &indices,
                            settings,
                            &mut *on_event,
                        )
                        .await;
                }
            }

            for (index, call) in calls.iter().enumerate() {
                // Dopo un'interruzione le chiamate rimaste ricevono comunque
                // un risultato: la cronologia deve restare coerente.
                if !cancelled && !run.control.checkpoint().await {
                    cancelled = true;
                }
                let output = if cancelled {
                    None
                } else if let Some(result) = parallel.remove(&index) {
                    self.log_action(run, call, &result);
                    result.output
                } else {
                    let known = known_urls(&chat);
                    let result = self
                        .run_call(run, call, settings, folders, &known, &mut *on_event)
                        .await;
                    self.log_action(run, call, &result);
                    result.output
                };
                cancelled |= output.is_none();
                let output = output.unwrap_or_else(|| ToolOutput::error("Interrotto dall'utente."));
                self.save_tool_result(conversation_id, call, &output)?;
                for &media_id in &output.media_ids {
                    on_event(ChatEvent::Media { id: media_id });
                }
                chat.push(ChatMessage {
                    tool_call_id: Some(call.id.clone()),
                    is_error: output.is_error,
                    ..ChatMessage::new("tool", output.content)
                });
                on_event(ChatEvent::Saved);
            }
            // Le catture dello schermo prese in questo giro (ADR 0033).
            if self.add_pending_screens(conversation_id, &mut chat, cancelled)? {
                on_event(ChatEvent::Saved);
            }
            if cancelled {
                break;
            }
        }

        // Strumenti attivi ma un modello che non sa usarli: lo si dice, invece
        // di lasciar credere che li abbia provati.
        let no_tools = matches!(target, Target::Local(loaded) if loaded.template.no_tools);
        if notice.is_none() && no_tools && !defs.is_empty() && !cancelled {
            notice = Some(chat::NOTICE_NO_TOOLS.to_string());
        }
        if notice.is_none() {
            notice = context_notice;
        }

        Ok(SendOutcome {
            conversation: self.store().conversation(conversation_id)?,
            assistant_message: last_reply,
            stats,
            cancelled,
            notice,
        })
    }

    pub(crate) fn save_tool_result(
        &self,
        conversation_id: i64,
        call: &ToolCall,
        output: &ToolOutput,
    ) -> Result<()> {
        self.store().add_message_with(
            conversation_id,
            "tool",
            &output.content,
            None,
            Some(&ToolData {
                call_id: Some(call.id.clone()),
                name: Some(call.name.clone()),
                is_error: output.is_error,
                media_ids: output.media_ids.clone(),
                ..Default::default()
            }),
            &[],
        )?;
        Ok(())
    }

    fn call_summary(&self, run: &RunScope<'_>, call: &ToolCall) -> String {
        if run.mcp.is_none_or(|set| !set.has(&call.name))
            && (call.name == tools::CREATE_IMAGE || call.name == tools::EDIT_IMAGE)
        {
            return self.media_tool_summary(call);
        }
        summary_of(run, call)
    }

    /// Annota l'azione nel registro (SI-6). Un registro che non si scrive non
    /// deve fermare il lavoro.
    pub(crate) fn log_action(&self, run: &RunScope<'_>, call: &ToolCall, result: &CallResult) {
        let (approval, is_error, text) = match &result.output {
            Some(output) => (result.approval, output.is_error, output.content.as_str()),
            None => ("interrupted", true, "Interrotto dall'utente."),
        };
        let summary = self.call_summary(run, call);
        let _ = self.store().add_action(&NewAction {
            conversation_id: run.conversation_id,
            session_id: run.session_id,
            source: &run.source,
            tool: &call.name,
            summary: &summary,
            approval,
            is_error,
            result: text,
        });
        self.prune_actions_if_due();
    }

    /// Le azioni compiute dagli strumenti, dalla più recente; con `session_id`
    /// solo quelle di una sessione.
    pub fn actions(&self, limit: u32, session_id: Option<i64>) -> Result<Vec<ActionRecord>> {
        self.store().actions(limit.clamp(1, 1000), session_id)
    }

    /// Per quanti giorni si tengono le voci del registro; `0` = per sempre.
    pub fn action_log_days(&self) -> Result<u32> {
        self.store().action_log_days()
    }

    /// Cambia la durata del registro e toglie subito le voci troppo vecchie.
    /// Restituisce quante voci sono state eliminate.
    pub fn set_action_log_days(&self, days: u32) -> Result<usize> {
        let store = self.store();
        store.set_setting(SETTING_ACTION_LOG_DAYS, &days.to_string())?;
        store.prune_actions_by_setting()
    }

    /// Svuota il registro delle azioni; restituisce quante voci c'erano.
    pub fn clear_actions(&self) -> Result<usize> {
        self.store().clear_actions()
    }

    /// Ripulisce il registro se dall'ultima volta è passato abbastanza tempo:
    /// l'app può restare aperta per settimane.
    pub(crate) fn prune_actions_if_due(&self) {
        let mut last = self
            .last_action_prune
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if last.elapsed() >= ACTION_PRUNE_INTERVAL {
            *last = std::time::Instant::now();
            let _ = self.store().prune_actions_by_setting();
        }
    }
}
