// Traduzione inglese dei testi che arrivano dal nucleo, che scrive in italiano:
// avvisi sotto le risposte, richieste di conferma, errori frequenti. Se il
// nucleo cambia uno di questi testi, va cambiato anche qui (altrimenti esce in
// italiano, senza altri danni).

/**
 * Righe che il nucleo aggiunge dentro i risultati degli strumenti (uscita
 * del terminale, elenchi troncati), tradotte una per una.
 */
export const TOOL_LINES_EN: Record<string, string> = {
  "--- uscita ---": "--- output ---",
  "--- errori ---": "--- errors ---",
  "(nessuna uscita)": "(no output)",
  "(cartella vuota)": "(empty folder)",
  "… e altre non mostrate.": "… and more not shown.",
  "[… risorsa troncata …]": "[… resource truncated …]",
};

/** Testi esatti. */
export const CORE_EN: Record<string, string> = {
  // Vista dello schermo del companion (ADR 0033)
  "Il modello del companion non vede le immagini: caricalo con il suo componente visivo (mmproj), oppure scegli un modello «occhi» nella pagina Companion.":
    "The companion's model can't see images: load it with its vision component (mmproj), or choose an “eyes” model on the Companion page.",
  "Neanche il modello «occhi» del companion vede le immagini: caricalo con il suo componente visivo (mmproj) o scegline un altro.":
    "The companion's “eyes” model can't see images either: load it with its vision component (mmproj) or choose another one.",
  "Lo schermo lo vedono solo i modelli locali: per mandarlo a un modello cloud permettilo nella pagina Companion (la schermata esce dal PC).":
    "Only local models see the screen: to send it to a cloud model allow it on the Companion page (the screenshot leaves the PC).",
  "La vista dello schermo è spenta nella pagina Companion.":
    "The screen view is turned off on the Companion page.",
  "Il modello «occhi» non ha descritto lo schermo.":
    "The “eyes” model did not describe the screen.",
  "Una voce delle esclusioni è troppo lunga.":
    "An exclusion entry is too long.",
  "Al massimo 200 voci per elenco di esclusioni.":
    "At most 200 entries per exclusion list.",
  "Su questo sistema il companion non sa ancora guardare lo schermo.":
    "On this system the companion can't look at the screen yet.",
  "Lo schermo non si può leggere.":
    "The screen can't be read.",
  "Schermo non trovato.":
    "Screen not found.",
  "Niente da catturare.":
    "Nothing to capture.",
  "Memoria per la cattura non disponibile.":
    "Memory for the capture is not available.",
  "Riprendere a guardare lo schermo":
    "Look at the screen again",
  "La zona scelta non è valida.": "The chosen area is not valid.",
  "Lo schermo è in pausa: l'utente ha chiesto di non guardare finché non dice di riprendere.":
    "The screen is paused: you asked it not to look until you say so.",
  // Risultati degli strumenti
  "Il server non offre risorse.": "The server offers no resources.",
  "(risorsa vuota)": "(empty resource)",
  "Elenca le risorse (documenti, file, dati) che il server mette a disposizione, con il loro indirizzo.":
    "Lists the resources (documents, files, data) the server makes available, with their address.",
  "Legge una risorsa del server dato il suo indirizzo (uri), preso da list_resources.":
    "Reads a server resource given its address (uri), taken from list_resources.",
  // Avvisi sotto le risposte
  "La risposta è stata troncata: raggiunto il limite di token per risposta.":
    "The reply was cut off: the per-reply token limit was reached.",
  "Il modello ha rifiutato di rispondere a questa richiesta.": "The model refused to answer this request.",
  "Questo modello non sa usare gli strumenti (file, ricerca web, documenti, server MCP): il suo template non li prevede, quindi ha risposto solo con quello che sa. Per usarli carica un modello che li supporta, come Qwen2.5 o Nemotron.":
    "This model cannot use tools (files, web search, documents, MCP servers): its template does not support them, so it answered only with what it knows. To use them, load a model that supports them, such as Qwen2.5 or Nemotron.",
  "Il modello ha usato strumenti troppe volte di seguito: mi sono fermato. Scrivi per farlo continuare.":
    "The model used tools too many times in a row, so it was stopped. Write to make it continue.",
  "Nuova conversazione": "New conversation",

  // Risultati degli strumenti
  "Interrotto dall'utente.": "Interrupted by the user.",
  "Non eseguito: raggiunto il limite di passi.": "Not run: step limit reached.",
  "L'utente ha negato il permesso per questa azione. Non riprovare: chiedigli come vuole procedere.":
    "The user denied permission for this action. Do not retry: ask them how they want to proceed.",
  "Strumento sconosciuto.": "Unknown tool.",
  "I parametri della chiamata non sono un oggetto JSON valido: riprova.":
    "The call parameters are not a valid JSON object: try again.",
  "Nessuna cartella concessa: l'utente deve aggiungerne una nelle Impostazioni.":
    "No folder granted: the user must add one in Settings.",

  // Errori frequenti
  "Agente non trovato: forse è stato eliminato.": "Agent not found: it may have been deleted.",

  // Più modelli locali (ADR 0029)
  "Il modello locale si sta caricando: aspetta.": "The local model is loading: wait.",
  "Questo modello non è caricato.": "This model is not loaded.",

  // Pianificazioni (ADR 0028)
  "Azione non disponibile in un'esecuzione pianificata: chiederebbe una conferma e nessuno può darla. Non riprovarla: fai ciò che puoi senza, e nel resoconto finale scrivi cosa non hai potuto fare e perché.":
    "Action not available in a scheduled run: it would ask for approval and nobody can give it. Do not retry it: do what you can without it, and in your final report say what you could not do and why.",
  "Esecuzione persa: all'ora stabilita l'app era chiusa o il PC spento.":
    "Run missed: the app was closed or the PC off at the set time.",
  "Il lavoro della volta precedente non era ancora finito.": "The previous run had not finished yet.",
  "Era caricato un altro modello e nessuno l'ha scaricato entro un'ora.":
    "Another model was loaded and nobody unloaded it within an hour.",
  "Il modello locale è rimasto occupato per un'ora.": "The local model stayed busy for an hour.",
  "L'agente usa un modello locale: scegli quale caricare.": "The agent uses a local model: choose which one to load.",
  "La data scelta è già passata.": "The chosen date has already passed.",
  "Questa pianificazione sta già lavorando.": "This schedule is already running.",
  "Pianificazione non trovata: forse è stata eliminata.": "Schedule not found: it may have been deleted.",
  "Scrivi il compito da eseguire.": "Write the task to run.",
  "Il compito è troppo lungo.": "The task is too long.",
  "L'intervallo va da 1 a 24 ore.": "The interval goes from 1 to 24 hours.",
  "Giorni della settimana non validi.": "Invalid days of the week.",
  "Allegato senza nome.": "Attachment without a name.",
  "Dai un nome al preset.": "Give the preset a name.",
  "Dai un nome al provider.": "Give the provider a name.",
  "Dai un nome al server MCP.": "Give the MCP server a name.",
  "Dai un nome all'agente.": "Give the agent a name.",
  "Ferma l'agente prima di eliminare la sessione.": "Stop the agent before deleting the session.",
  "Fermato durante l'avvio dei server MCP.": "Stopped while starting the MCP servers.",
  "Il file non è di testo: non si può modificare.": "The file is not text: it cannot be edited.",
  "Il file scelto non è un preset valido.": "The chosen file is not a valid preset.",
  "Il sito ha risposto con un rinvio non valido.": "The site replied with an invalid redirect.",
  "Il sito ha risposto con un rinvio senza destinazione.": "The site replied with a redirect without a destination.",
  "Indica il comando che avvia il server MCP.": "Enter the command that starts the MCP server.",
  "Indirizzo non valido: deve essere completo, con https://.": "Invalid address: it must be complete, with https://.",
  "Indirizzo senza nome del sito.": "Address without a site name.",
  "Inserisci prima la chiave API di questo provider.": "First enter this provider's API key.",
  "L'agente sta già lavorando.": "The agent is already working.",
  "La definizione dell'agente di questa sessione è illeggibile.": "This session's agent definition is unreadable.",
  "La ricerca è vuota.": "The search is empty.",
  "La richiesta non contiene messaggi.": "The request contains no messages.",
  "La sessione non sta lavorando.": "The session is not working.",
  "Nessun modello locale caricato.": "No local model loaded.",
  "Nome del file non valido.": "Invalid file name.",
  "Nome del repository non valido.": "Invalid repository name.",
  "Provider non trovato: forse è stato eliminato.": "Provider not found: it may have been deleted.",
  "Scrivi il compito da affidare all'agente.": "Write the task to give the agent.",
  "Scrivi qualcosa all'agente.": "Write something to the agent.",
  "Sessione non trovata: forse è stata eliminata.": "Session not found: it may have been deleted.",
  "Troppi rinvii: il sito non porta a una pagina.": "Too many redirects: the site does not lead to a page.",
  "Un'installazione è già in corso.": "An installation is already in progress.",
  "Il modello bozza scelto non va con questo modello: serve un modello più piccolo con lo stesso vocabolario.":
    "The chosen draft model does not go with this model: it needs a smaller model with the same vocabulary.",
  "Un adattatore LoRA scelto non c'è più accanto al modello: toglilo nella scheda del modello.":
    "A chosen LoRA adapter is no longer next to the model: remove it in the model's card.",
  "Il percorso di un adattatore LoRA contiene una virgola: llama.cpp non lo sa leggere. Rinomina la cartella o il file.":
    "The path of a LoRA adapter contains a comma: llama.cpp cannot read it. Rename the folder or the file.",
  "llama-server non ha accettato la forza degli adattatori LoRA.": "llama-server did not accept the strength of the LoRA adapters.",
  "Non c'è una versione più recente di llama.cpp da installare.": "There is no newer version of llama.cpp to install.",
  "La release più recente di llama.cpp non ha ancora i file per questa variante.":
    "The latest llama.cpp release does not have the files for this variant yet.",
  "Si possono leggere solo pagine http:// o https://.": "Only http:// or https:// pages can be read.",
  "Indirizzo non valido.": "Invalid address.",
  "Il file scelto non è un backup di PersonAIly Hub.": "The chosen file is not a PersonAIly Hub backup.",
  "Nessun aggiornamento da installare: controlla di nuovo.": "No update to install: check again.",
  "Questa è la versione portatile: scarica la nuova dalla pagina delle release.":
    "This is the portable version: download the new one from the releases page.",

  // Errori meno frequenti
  "Il limite di spesa deve essere un numero positivo.": "The spending limit must be a positive number.",
  "Ferma l'agente prima di annullare le sue modifiche.": "Stop the agent before undoing its changes.",
  "Il modello di embedding non è nella libreria.": "The embedding model is not in the library.",
  "Scegli un modello di embedding in Impostazioni → Documenti consultabili.":
    "Choose an embedding model in Settings → Searchable documents.",
  "L'indicizzazione è già in corso.": "Indexing is already running.",
  "Nessun brano pertinente nei documenti.": "No relevant passage in the documents.",
  'Il modello caricato non sa completare il codice in linea (gli manca il "fill-in-the-middle"): carica un modello per il codice, come Qwen2.5-Coder.':
    'The loaded model cannot complete code inline (it lacks "fill-in-the-middle"): load a code model, such as Qwen2.5-Coder.',
  "Collocazione ibrida: scegli quanti layer mettere sulla GPU (almeno uno, non tutti).":
    "Hybrid placement: choose how many layers go on the GPU (at least one, not all).",
  "Questa sessione non ha un punto di ripristino.": "This session has no restore point.",
  "Il punto di ripristino non c'è più.": "The restore point no longer exists.",
  "Cartelle riportate a prima della sessione.": "Folders brought back to before the session.",
  "L'API locale non è attiva.": "The local API is not running.",
  "non è un file GGUF": "not a GGUF file",
  "Il file di blocco del nucleo non si riesce a creare.": "The core lock file cannot be created.",
  "Questa versione di llama.cpp non è installata.": "This version of llama.cpp is not installed.",
  "Questa versione di llama.cpp è in uso: scarica prima il modello.":
    "This version of llama.cpp is in use: unload the model first.",
  "Un'installazione è in corso: riprova quando finisce.": "An installation is in progress: try again when it finishes.",
  "La cartella di destinazione non è tra quelle della libreria.":
    "The destination folder is not one of the library folders.",
  "Questo file si sta già scaricando.": "This file is already downloading.",
  "Si può modificare solo un tuo messaggio.": "Only your own messages can be edited.",
  "Il messaggio è vuoto.": "The message is empty.",
  "Questa conversazione sta già rispondendo: aspetta o interrompi la risposta.":
    "This conversation is already replying: wait or stop the reply.",
  "Il modello locale caricato non legge le immagini: caricalo con il suo componente visivo (mmproj), scegli un modello cloud che le supporti, oppure togli l'immagine.":
    "The loaded local model cannot read images: load it with its vision component (mmproj), choose a cloud model that supports them, or remove the image.",
  "Un server MCP di questo agente è stato eliminato: togli il segno dall'agente o configura di nuovo il server nelle Impostazioni.":
    "An MCP server of this agent was deleted: untick it in the agent or set the server up again in Settings.",
  "Interrotto prima del risultato.": "Interrupted before the result.",
  "il caricamento del modello ha superato il tempo massimo": "loading the model took longer than the time limit",
  "Ogni variabile d'ambiente ha bisogno di un nome valido.": "Every environment variable needs a valid name.",
  "Metodo non supportato": "Method not supported",
  "[Immagine restituita dal server: non mostrata al modello]": "[Image returned by the server: not shown to the model]",
  "[Audio restituito dal server: non mostrato al modello]": "[Audio returned by the server: not shown to the model]",
  "L'indirizzo deve iniziare con https:// (http:// è ammesso solo per questo computer): altrimenti la chiave API viaggerebbe in chiaro.":
    "The address must start with https:// (http:// is allowed only for this computer): otherwise the API key would travel unencrypted.",
  "L'indirizzo contiene uno spazio: incolla solo l'indirizzo, ad esempio https://api.esempio.com/v1.":
    "The address contains a space: paste only the address, for example https://api.example.com/v1.",
  "Messaggio non trovato: forse è stato eliminato.": "Message not found: it may have been deleted.",
  "Conversazione non trovata.": "Conversation not found.",
  "Da questo messaggio non si può ramificare: aspetta il risultato di uno strumento.":
    "You can't branch from this message: it is waiting for a tool's result.",
  "il PDF ha una struttura che non so interpretare": "the PDF has a structure that cannot be read",
  "Percorso senza nome di file.": "Path without a file name.",
  "old_text è vuoto: indica il testo da sostituire.": "old_text is empty: give the text to replace.",
  "old_text non compare nel file: rileggilo e copia il testo esatto.":
    "old_text does not appear in the file: read it again and copy the exact text.",
  "Il comando è stato terminato.": "The command was terminated.",
  "Il nucleo è quello dell'app desktop: si chiude chiudendo l'app.":
    "The core belongs to the desktop app: it closes when the app is closed.",
  "Il modello non è nella libreria: aggiungi la sua cartella nella pagina Modelli dell'app.":
    "The model is not in the library: add its folder on the app's Models page.",
  "Le pagine web non possono usare l'API locale.": "Web pages cannot use the local API.",
  "Indirizzo non ammesso.": "Address not allowed.",
  "Un'altra copia dell'app è già aperta: l'API locale è la sua.":
    "Another copy of the app is already open: the local API is its own.",
  "Le immagini vanno inviate come data URL in base64, non come indirizzo web.":
    "Images must be sent as base64 data URLs, not as web addresses.",
  "Immagine non valida: serve un data URL in base64.": "Invalid image: a base64 data URL is needed.",
  "Token mancante o sbagliato: lo trovi nell'app, in Impostazioni → API locale.":
    "Missing or wrong token: you find it in the app, under Settings → Local API.",
  "Indirizzo sconosciuto.": "Unknown address.",
  "non riceve più messaggi.": "no longer receives messages.",
  "ha chiuso il collegamento.": "closed the connection.",
  "Indica l'indirizzo completo del server MCP (https://…).": "Enter the full address of the MCP server (https://…).",
  "L'indirizzo del server MCP deve iniziare con https:// (http:// solo per un server su questo computer).":
    "The MCP server address must start with https:// (http:// only for a server on this computer).",
  "Ogni intestazione HTTP ha bisogno di un nome valido (lettere, cifre e trattini).":
    "Every HTTP header needs a valid name (letters, digits and hyphens).",
  // Skill (ADR 0023)
  "Lo SKILL.md deve cominciare con un'intestazione tra due righe «---» che contiene name e description.":
    "SKILL.md must start with a header between two “---” lines containing name and description.",
  "Manca la descrizione della skill: è ciò che il modello legge per decidere quando usarla.":
    "The skill has no description: it is what the model reads to decide when to use it.",
  "La descrizione della skill è troppo lunga (al massimo 1024 caratteri).":
    "The skill description is too long (1024 characters at most).",
  "Manca il file SKILL.md o non si legge.": "SKILL.md is missing or cannot be read.",
  "La skill è troppo grande: al massimo 200 file e 20 MB.": "The skill is too big: 200 files and 20 MB at most.",
  "Nella cartella o nello zip scelto non c'è un file SKILL.md.": "There is no SKILL.md file in the chosen folder or zip.",
  "Il file scelto non è un archivio .zip leggibile.": "The chosen file is not a readable .zip archive.",
  "Lo zip contiene più skill: importale una alla volta.": "The zip contains several skills: import them one at a time.",
  "Questa skill non esiste più.": "This skill no longer exists.",
  "Il server di questo prompt non è più attivo.": "The server of this prompt is no longer running.",
  "Questa conversazione non usa server MCP.": "This conversation uses no MCP servers.",
  // Plugin (ADR 0026)
  "Il plugin è troppo grande: al massimo 500 file e 50 MB.": "The plugin is too big: 500 files and 50 MB at most.",
  "Nella cartella o nello zip scelto non c'è un plugin (manca .claude-plugin/plugin.json).":
    "There is no plugin in the chosen folder or zip (.claude-plugin/plugin.json is missing).",
  "Lo zip contiene più plugin: importali uno alla volta.": "The zip contains several plugins: import them one at a time.",
  "Questo plugin non è installato.": "This plugin is not installed.",
  "Il plugin non ha più questo comando.": "The plugin no longer has this command.",
  "Il file di questo comando non c'è più: reinstalla il plugin.": "This command's file is gone: reinstall the plugin.",
  "Il file dei server MCP indicato nel manifest non c'è.": "The MCP server file named in the manifest is missing.",
  "Il plugin contiene hooks: l'app non li supporta e li salta.": "The plugin contains hooks: the app does not support them and skips them.",
  "Il plugin contiene server LSP: l'app non li supporta e li salta.": "The plugin contains LSP servers: the app does not support them and skips them.",
  "Il plugin contiene stili di risposta: l'app non li supporta e li salta.": "The plugin contains output styles: the app does not support them and skips them.",
  // Accesso OAuth ai server MCP (ADR 0024)
  "Il server non chiede un accesso OAuth: scegli «Intestazioni» (o nessuna) nel modulo del server.":
    "The server does not ask for an OAuth sign-in: choose “Headers” (or none) in the server form.",
  "Il server non indica il suo server di autorizzazione.": "The server does not name its authorization server.",
  "Il server di autorizzazione non pubblica i suoi metadati: l'accesso non si può fare.":
    "The authorization server does not publish its metadata: the sign-in cannot be done.",
  "Il server di autorizzazione non supporta PKCE con S256: l'accesso sarebbe insicuro.":
    "The authorization server does not support PKCE with S256: the sign-in would be unsafe.",
  "Il server di autorizzazione non indica la pagina di accesso.": "The authorization server does not name its sign-in page.",
  "Il server di autorizzazione non indica dove chiedere i token.": "The authorization server does not say where to request tokens.",
  "Il servizio non permette all'app di registrarsi da sola: registra un'app OAuth presso il servizio (indirizzo di ritorno http://127.0.0.1/callback) e scrivi il suo Client ID nel modulo.":
    "The service does not let the app register itself: register an OAuth app with the service (redirect address http://127.0.0.1/callback) and enter its Client ID in the form.",
  "Il servizio non ha restituito il codice di accesso.": "The service did not return the sign-in code.",
  "Salva il server prima di fare l'accesso.": "Save the server before signing in.",
  "Questo server non usa l'accesso dal browser: sceglilo nel modulo e salva.":
    "This server does not use browser sign-in: choose it in the form and save.",
  "Nessun accesso in corso per questo server.": "No sign-in in progress for this server.",
  "L'accesso è già in attesa.": "The sign-in is already waiting.",
  "L'accesso non è stato completato entro 5 minuti: riprova.": "The sign-in was not completed within 5 minutes: try again.",
  "Accesso annullato.": "Sign-in cancelled.",
  "Salva il server e fai l'accesso prima di provarlo.": "Save the server and sign in before testing it.",
  // Modelli di riserva
  "La coda di riserva accetta solo modelli cloud.": "The fallback queue accepts only cloud models.",

  // Voce in chat (ADR 0032)
  "Windows non lascia usare il microfono a questa app. Apri Impostazioni → Privacy e sicurezza → Microfono e consenti l'accesso alle app desktop.":
    "Windows does not let this app use the microphone. Open Settings → Privacy & security → Microphone and allow access for desktop apps.",
  "Il sistema non lascia usare il microfono a questa app. Controlla i permessi del microfono nelle impostazioni audio di sistema.":
    "The system does not let this app use the microphone. Check microphone permissions in your system audio settings.",
  "Non trovo un microfono: collegane uno o sceglilo in Impostazioni → Voce.":
    "No microphone found: connect one or choose it in Settings → Voice.",
  "Non trovo un altoparlante o delle cuffie: collegali o sceglili in Impostazioni → Voce.":
    "No speaker or headphones found: connect them or choose them in Settings → Voice.",
  "Il microfono non risponde.": "The microphone does not respond.",
  "Il microfono è già acceso.": "The microphone is already on.",
  "Il microfono non è acceso.": "The microphone is not on.",
  "Troppo breve: tieni premuto il pulsante mentre parli.": "Too short: hold the button down while you speak.",
  "Si sta trascrivendo un file: la dettatura riprende quando finisce (pagina Trascrizione).":
    "A file is being transcribed: dictation is available again when it finishes (Transcription page).",
  "Non c'è una voce italiana per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce italiana in Windows (Impostazioni → Ora e lingua → Voce).":
    "There is no Italian voice to read with: download one in Settings → Voice, or add an Italian voice in Windows (Settings → Time & language → Speech).",
  "Non c'è una voce italiana per leggere: scaricane o aggiungine una in Impostazioni → Voce.":
    "There is no Italian voice to read with: download or add one in Settings → Voice.",
  "Non c'è una voce inglese per leggere: scaricane una in Impostazioni → Voce, o aggiungi una voce inglese in Windows (Impostazioni → Ora e lingua → Voce).":
    "There is no English voice to read with: download one in Settings → Voice, or add an English voice in Windows (Settings → Time & language → Speech).",
  "Non c'è una voce inglese per leggere: scaricane o aggiungine una in Impostazioni → Voce.":
    "There is no English voice to read with: download or add one in Settings → Voice.",
  "sherpa-onnx non è installato: installalo da Impostazioni → Voce.":
    "sherpa-onnx is not installed: install it from Settings → Voice.",
  "Questa voce di Windows non c'è più: scegline un'altra in Impostazioni → Voce.":
    "This Windows voice is no longer there: choose another one in Settings → Voice.",
  "La voce Piper non si carica: prova a scaricarla di nuovo.": "The Piper voice does not load: try downloading it again.",
  "La voce Piper non ha prodotto audio.": "The Piper voice produced no audio.",
  "Voce Piper sconosciuta.": "Unknown Piper voice.",
  "Un download della voce è già in corso.": "A voice download is already in progress.",
  "Un download della voce è in corso: riprova quando finisce.": "A voice download is in progress: try again when it finishes.",
  "Le voci Piper non sono ancora disponibili su questo sistema.": "Piper voices are not available on this system yet.",
  "La velocità della voce va da 0,5 a 2.": "The voice speed goes from 0.5 to 2.",
  "Modello vocale personalizzato sconosciuto.": "Unknown custom voice model.",
  "Voce campionata sconosciuta.": "Unknown sampled voice.",
  "Le voci campionate non sono ancora disponibili su questo sistema.": "Sampled voices are not available on this system yet.",
  "Il campione audio della voce non è più presente sul disco.": "The voice audio sample is no longer on disk.",
  "Il campione vocale è troppo corto: registra o scegli almeno 1 secondo di voce.":
    "The voice sample is too short: record or choose at least 1 second of speech.",
  "Non ho sentito voce nel campione: riprova più vicino al microfono o con un file più chiaro.":
    "No voice was heard in the sample: try closer to the microphone or use a clearer audio file.",
  "Per usare una voce campionata scarica o carica Pocket TTS in Impostazioni → Voce.":
    "To use a sampled voice, download or load Pocket TTS in Settings → Voice.",
  "Il modello per le voci campionate (Pocket TTS) non si carica: prova a scaricarlo di nuovo.":
    "The sampled-voice model (Pocket TTS) could not be loaded: try downloading it again.",
  "Questa versione di sherpa-onnx non supporta le voci campionate.":
    "This version of sherpa-onnx does not support sampled voices.",
  "Il file audio scelto non esiste.": "The chosen audio file does not exist.",
  "Il file o la cartella scelta non esiste.": "The chosen file or folder does not exist.",
  "Scegli un file .onnx (Piper) oppure una cartella con un modello TTS per sherpa-onnx.":
    "Choose an .onnx file (Piper) or a folder containing a sherpa-onnx TTS model.",
  "Accanto al file .onnx manca il file .onnx.json (Piper) o tokens.txt (sherpa-onnx).":
    "Next to the .onnx file, either .onnx.json (Piper) or tokens.txt (sherpa-onnx) is missing.",
  "Il file .onnx non ha i metadati di sherpa-onnx e manca il file .onnx.json per aggiungerli.":
    "The .onnx file lacks sherpa-onnx metadata and .onnx.json is missing to add them.",
  "Cartella non riconosciuta come modello vocale sherpa-onnx (Piper/VITS, Kokoro o Matcha). Se manca espeak-ng-data, scarica prima almeno una voce Piper.":
    "Folder not recognized as a sherpa-onnx voice model (Piper/VITS, Kokoro, or Matcha). If espeak-ng-data is missing, download at least one Piper voice first.",
  "Questa cartella contiene Pocket TTS (per le voci campionate): caricala dalla sezione «Voci campionate».":
    "This folder contains Pocket TTS (for sampled voices): load it from the “Sampled voices” section.",
  "Questa cartella non contiene un modello Pocket TTS (servono lm_flow, lm_main, encoder, decoder, text_conditioner, vocab.json e token_scores.json).":
    "This folder does not contain a Pocket TTS model (needs lm_flow, lm_main, encoder, decoder, text_conditioner, vocab.json, and token_scores.json).",
  "Questa cartella non contiene un modello di dettatura sherpa-onnx (servono encoder*.onnx, decoder*.onnx, joiner*.onnx e tokens.txt).":
    "This folder does not contain a sherpa-onnx dictation model (needs encoder*.onnx, decoder*.onnx, joiner*.onnx, and tokens.txt).",
  "Scegli un file modello Piper .onnx.": "Choose a Piper .onnx model file.",
  "La voce campionata del personaggio deve essere un file .wav.": "The character's sampled voice must be a .wav file.",
  "File di configurazione .onnx.json non leggibile.": "Could not read the .onnx.json configuration file.",
  "Il file .onnx.json non è un JSON valido.": "The .onnx.json file is not valid JSON.",
  "Nel file .onnx.json manca phoneme_id_map.": "The .onnx.json file is missing phoneme_id_map.",
  "Nel file .onnx.json non ci sono simboli (phoneme_id_map).": "The .onnx.json file has no symbols (phoneme_id_map).",
  "Modello sconosciuto.": "Unknown model.",
  // Corsia della voce (ADR 0035)
  "La dettatura veloce non è ancora disponibile su questo sistema.": "Fast dictation is not available on this system yet.",
  "Il modello della dettatura non si carica: prova a scaricarlo di nuovo.":
    "The dictation model does not load: try downloading it again.",
  "La dettatura non è riuscita a partire.": "Dictation could not start.",
  "Il modello della dettatura non è scaricato: scaricalo da Impostazioni → Voce.":
    "The dictation model is not downloaded: download it from Settings → Voice.",

  // Trascrizione (ADR 0031)
  "Questa versione di whisper.cpp non è installata.": "This version of whisper.cpp is not installed.",
  "Una trascrizione è in corso: fermala o aspetta che finisca.": "A transcription is in progress: stop it or wait for it to finish.",
  "Modello di trascrizione sconosciuto.": "Unknown transcription model.",
  "Questo file non è un modello di trascrizione supportato (Whisper ggml .bin oppure Parakeet .bin/.gguf).":
    "This file is not a supported transcription model (Whisper ggml .bin or Parakeet .bin/.gguf).",
  "Questo modello non è tra quelli della trascrizione.": "This model is not one of the transcription models.",
  "Il file da trascrivere non esiste.": "The file to transcribe does not exist.",
  "Questo file non è in un formato audio che so leggere (MP3, M4A/AAC, FLAC, OGG Vorbis, WAV).": "This file is not in an audio format I can read (MP3, M4A/AAC, FLAC, OGG Vorbis, WAV).",
  "Questa trascrizione non è disponibile.": "This transcript is not available.",
  "whisper.cpp non è installato: installalo dalla pagina Trascrizione.": "whisper.cpp is not installed: install it from the Transcription page.",
  "Scegli o scarica un modello di trascrizione dalla pagina Trascrizione.": "Choose or download a transcription model from the Transcription page.",
  "Codice di lingua non valido.": "Invalid language code.",
  "Il file del modello di trascrizione non esiste.": "The transcription model file does not exist.",
  "Trascrizione allegata non valida.": "Invalid attached transcript.",
  "whisper-server non è partito entro il tempo massimo.": "whisper-server did not start within the time limit.",
  "Questo modello non sa tradurre: per la traduzione scegline uno che traduce (large-v3, medium o small).":
    "This model cannot translate: for translation choose one that translates (large-v3, medium or small).",
  "Per tradurre serve un modello che sa tradurre (large-v3, medium o small): scaricalo dalla pagina Trascrizione. I modelli turbo e Parakeet non traducono.":
    "Translating needs a model that can translate (large-v3, medium or small): download it from the Transcription page. The turbo and Parakeet models do not translate.",
  "Questa versione di whisper.cpp non contiene parakeet-cli: reinstallala dalla pagina Trascrizione.":
    "This version of whisper.cpp does not contain parakeet-cli: reinstall it from the Transcription page.",
  // Companion sul desktop (ADR 0033)
  "Il personaggio è troppo grande: al massimo 200 file e 300 MB.": "The character is too big: at most 200 files and 300 MB.",
  "Nella cartella o nello zip scelto non c'è un file companion.json.": "The chosen folder or zip has no companion.json file.",
  "Lo zip contiene più personaggi: importali uno alla volta.": "The zip contains more than one character: import them one at a time.",
  "companion.json è troppo grande.": "companion.json is too big.",
  "companion.json non è un testo UTF-8.": "companion.json is not UTF-8 text.",
  "Questo personaggio usa un formato più nuovo: aggiorna l'app.": "This character uses a newer format: update the app.",
  "Il nome del personaggio va da 1 a 40 caratteri.": "The character's name goes from 1 to 40 characters.",
  "Descrizione, autore o condizioni d'uso sono troppo lunghi.": "Description, author or terms of use are too long.",
  "Il carattere è troppo lungo: al massimo 8000 caratteri.": "The personality is too long: at most 8000 characters.",
  "Manca l'immagine dello stato «idle» (fermo), l'unica obbligatoria.": "The image of the “idle” state, the only required one, is missing.",
  "Al massimo 20 emozioni in più.": "At most 20 extra emotions.",
  "Il file non è un modello VRM.": "The file is not a VRM model.",
  "Non riesco ad aprire il modello VRM.": "I can't open the VRM model.",
  "Il modello VRM è troppo grande (al massimo 250 MB).": "The VRM model is too big (at most 250 MB).",
  "Il file è un modello 3D ma non un VRM: servono le informazioni del personaggio (per esempio un file esportato da VRoid Studio).":
    "The file is a 3D model but not a VRM: it needs the character information (for example a file exported by VRoid Studio).",
  "Il modello VRM non ha una miniatura.": "The VRM model has no thumbnail.",
  "Il personaggio di base non ha un modello VRM.": "The built-in character has no VRM model.",
  "Questo personaggio non ha un modello VRM.": "This character has no VRM model.",
  "Scegli un modello .vrm.": "Choose a .vrm model.",
  "Voce del personaggio non valida.": "Invalid character voice.",
  "Personaggio sconosciuto.": "Unknown character.",
  "Questo personaggio non ha un avatar a immagini.": "This character has no image avatar.",
  "Il personaggio di base non si modifica: duplicalo e modifica la copia.": "The built-in character cannot be changed: duplicate it and change the copy.",
  "L'immagine dello stato «idle» (fermo) è obbligatoria.": "The image of the “idle” state is required.",
  "Scegli un'immagine PNG, GIF, WebP, SVG o JPEG.": "Choose a PNG, GIF, WebP, SVG or JPEG image.",
  "L'immagine è troppo grande (al massimo 20 MB).": "The image is too big (at most 20 MB).",
  "La grandezza del companion va da 0,5 a 2.": "The companion's size goes from 0.5 to 2.",
  "Parametri di generazione non validi.": "Invalid generation parameters.",
  "Altezza e larghezza del personaggio vanno dal 50% al 300%.": "The character's height and width go from 50% to 300%.",
  "Al massimo 240 minuti prima di dormire.": "At most 240 minutes before sleeping.",
  "La voce Piper del personaggio è un modello .onnx con il suo tokens.txt.":
    "The character's Piper voice is an .onnx model with its tokens.txt.",
  "La voce del personaggio non è nel formato di sherpa-onnx (mancano i metadati del modello): convertila con lo script di sherpa-onnx per le voci Piper.":
    "The character's voice is not in the sherpa-onnx format (the model metadata is missing): convert it with the sherpa-onnx script for Piper voices.",
  "La voce del personaggio ha bisogno dei dati di espeak-ng: scarica una voce Piper in Impostazioni → Voce, oppure mettili nel personaggio.":
    "The character's voice needs the espeak-ng data: download a Piper voice in Settings → Voice, or put them in the character.",
  "Il personaggio di base non ha file sul disco.": "The built-in character has no files on disk.",
  // Memoria a lungo termine (ADR 0036)
  "Il ricordo è vuoto.": "The memory is empty.",
  "Memoria sconosciuta.": "Unknown memory.",
  "Un ricordo è una frase breve: al massimo 300 caratteri.": "A memory is a short sentence: at most 300 characters.",
  // Iniziativa e scheda del companion (ADR 0033, fase 4)
  "Gli interventi spontanei al giorno vanno da 1 a 200.": "Spontaneous messages per day go from 1 to 200.",
  "Orario di silenzio non valido.": "Invalid quiet hours.",
  "I commenti sullo schermo vanno da 5 a 240 minuti.": "Screen comments go from 5 to 240 minutes.",
  "Le pause vanno da 15 a 240 minuti.": "Breaks go from 15 to 240 minutes.",
  "La modalità fantasma ha bisogno di una scorciatoia diversa da quella per parlare.": "Ghost mode needs a shortcut different from the one for talking.",
  "Al massimo 8 tratti nella scheda.": "At most 8 traits in the sheet.",
  "Al massimo 5 esempi di battute.": "At most 5 example lines.",
  "Quanto è chiacchierone va da -1 a 1.": "Chattiness goes from -1 to 1.",
  "Un campo della scheda è troppo lungo: al massimo 600 caratteri.": "A field of the sheet is too long: at most 600 characters.",
  "La scheda è troppo lunga: al massimo 8000 caratteri in tutto.": "The sheet is too long: at most 8000 characters in all.",
  "Il modello non ha scritto una scheda valida: riprova o compilala a mano.": "The model didn't write a valid sheet: try again or fill it in by hand.",
  "Il modello non ha risposto.": "The model didn't answer.",
  "Scrivi due righe sul personaggio.": "Write a couple of lines about the character.",
  "La descrizione è troppo lunga: al massimo 2000 caratteri.": "The description is too long: at most 2000 characters.",
  // Sintesi vocale in file (ADR 0039)
  "Windows non ha il codificatore MP3 (Media Foundation): nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative). Intanto puoi salvare in WAV.":
    "Windows has no MP3 encoder (Media Foundation): on \"N\" editions add it with the Media Feature Pack (Settings → Apps → Optional features). Meanwhile you can save as WAV.",
  "Si possono aprire solo file .txt e .md.": "Only .txt and .md files can be opened.",
  "Il file non è in UTF-8: salvalo in UTF-8 e riprova.": "The file is not in UTF-8: save it as UTF-8 and try again.",
  "Non c'è niente da leggere in questo testo.": "There is nothing to read in this text.",
  "Lingua non disponibile: scegli italiano o inglese.": "Language not available: choose Italian or English.",
  "Scegli dove salvare il file audio.": "Choose where to save the audio file.",
  "La destinazione è una cartella, non un file.": "The destination is a folder, not a file.",
  "La cartella in cui salvare il file audio non esiste.": "The folder to save the audio file in does not exist.",
  "Il file audio non c'è più.": "The audio file is no longer there.",
  "La creazione del file audio è stata interrotta.": "Creating the audio file was interrupted.",
  "Il file WAV supererebbe i 4 GB: usa l'MP3 o dividi il testo.": "The WAV file would exceed 4 GB: use MP3 or split the text.",
  "Manca la libreria MP3 di sistema (libmp3lame): installa il pacchetto lame/libmp3lame della tua distribuzione, oppure salva in WAV.":
    "The system MP3 library (libmp3lame) is missing: install your distribution's lame/libmp3lame package, or save as WAV.",
  "Apri le impostazioni audio del sistema.": "Open your system audio settings.",
  "Cattura dello schermo non disponibile: installa uno strumento compatibile (grim, spectacle, gnome-screenshot o scrot).":
    "Screen capture is not available: install a supported tool (grim, spectacle, gnome-screenshot, or scrot).",
  "Formato PNG della cattura non supportato.": "Unsupported screenshot PNG format.",
  "Questa variante di whisper.cpp non è disponibile per questo sistema.": "This whisper.cpp variant is not available for this system.",
  "Questa variante di stable-diffusion.cpp non è disponibile per questo sistema.": "This stable-diffusion.cpp variant is not available for this system.",
  "La creazione di file audio non è disponibile qui.": "Creating audio files is not available here.",
  // Immagini e video (ADR 0040)
  "Nome del dispositivo non valido.": "Invalid device name.",
  "Modello di immagini sconosciuto.": "Unknown image model.",
  "La cartella per le immagini non esiste: scegline una che c'è.": "The images folder does not exist: choose one that does.",
  "stable-diffusion.cpp non è installato: installalo dalla pagina Immagini e video.": "stable-diffusion.cpp is not installed: install it from the Images and video page.",
  "La release più recente di stable-diffusion.cpp non ha i file per questa variante.": "The latest stable-diffusion.cpp release has no files for this variant.",
  "Questa versione di stable-diffusion.cpp non è installata.": "This version of stable-diffusion.cpp is not installed.",
  "Un'immagine è in lavorazione: interrompila o aspetta che finisca.": "An image is being created: stop it or wait for it to finish.",
  "Un file di questo modello si sta già scaricando con un altro: aspetta che finisca.": "A file of this model is already downloading with another one: wait for it to finish.",
  "Il modello si sta scaricando: interrompi prima il download.": "The model is downloading: stop the download first.",
  "Scegli o scarica un modello di immagini dalla pagina Immagini e video.": "Choose or download an image model from the Images and video page.",
  "Scrivi che cosa creare.": "Write what to create.",
  "L'immagine di partenza non esiste più.": "The starting image no longer exists.",
  "L'immagine è troppo grande (al massimo 64 MB).": "The image is too large (64 MB at most).",
  "L'immagine di partenza deve essere un PNG o un JPEG.": "The starting image must be a PNG or a JPEG.",
  "Il file non c'è più.": "The file is no longer there.",
  "Questa voce della galleria non c'è più.": "This gallery item is no longer there.",
  "sd-server ha restituito un PNG non valido.": "sd-server returned an invalid PNG.",
  // Immagini: Modifica, LoRA, modelli aggiunti (ADR 0040, fase 2)
  "Scrivi che cosa cambiare.": "Write what to change.",
  "Scrivi che cosa mettere nella zona dipinta.": "Write what to put in the painted area.",
  "Scegli il modello del catalogo da cui prendere gli altri file.": "Choose the catalog model to take the other files from.",
  "Questo modello non ha un file principale da sostituire.": "This model has no main file to replace.",
  "Questo LoRA non c'è più.": "This LoRA is no longer there.",
  "Il file scelto non esiste.": "The chosen file does not exist.",
  "Il file scelto è troppo piccolo per essere un modello.": "The chosen file is too small to be a model.",
  "Un LoRA scelto non c'è più: toglilo dal modulo.": "A chosen LoRA is no longer there: remove it from the form.",
  "Scegli l'immagine da modificare.": "Choose the image to edit.",
  "L'immagine da modificare non esiste più.": "The image to edit no longer exists.",
  "L'immagine di partenza non c'è più.": "The starting image is no longer there.",
  "L'immagine di partenza dev'essere PNG o JPEG.": "The starting image must be PNG or JPEG.",
  "L'immagine deve essere un PNG o un JPEG.": "The image must be a PNG or a JPEG.",
  "Scegli di quanto allargare almeno un lato.": "Choose how much to extend at least one side.",
  "Si può allargare al massimo di 4 volte la misura dell'immagine per lato.": "You can extend by at most 4 times the image size per side.",
  "Dipingi la zona da rifare.": "Paint the area to redo.",
  "La maschera di questa modifica non c'è più: dipingila di nuovo.": "The mask of this edit is no longer there: paint it again.",
  "La maschera è troppo grande.": "The mask is too large.",
  "La maschera non è un PNG valido.": "The mask is not a valid PNG.",
  "La maschera deve essere un PNG.": "The mask must be a PNG.",
  "La maschera non ha la misura dell'immagine: dipingila di nuovo.": "The mask does not match the image size: paint it again.",
  // Immagini: servizi cloud (ADR 0040, fase 3)
  "Questo provider non è ancora supportato per la creazione di immagini.": "This provider is not yet supported for image creation.",
  "Il servizio ha restituito un'immagine in un formato non supportato (serve PNG o JPEG).": "The service returned an image in an unsupported format (PNG or JPEG required).",
  "Il servizio non ha restituito nessuna immagine.": "The service returned no image.",
  "La risposta del servizio non contiene i dati dell'immagine.": "The service response does not contain the image data.",
  "L'immagine ricevuta dal servizio non è valida.": "The image received from the service is not valid.",
  "Scegli un servizio cloud.": "Choose a cloud service.",
  "L'ingrandimento ×2 o ×4 è disponibile solo in locale.": "×2 or ×4 upscaling is only available locally.",
  "Google Gemini modifica solo a parole: per rifare una zona o allargare la tela usa un modello locale o OpenAI.":
    "Google Gemini only edits with words: to redo an area or extend the canvas, use a local model or OpenAI.",
  "Scegli un modello cloud per le immagini.": "Choose a cloud image model.",
  "Questa versione di stable-diffusion.cpp non ha sd-cli: reinstallala dalla pagina Immagini e video.": "This stable-diffusion.cpp version has no sd-cli: reinstall it from the Images and video page.",
  // Video: Crea in locale e nel cloud (ADR 0040, fase 4)
  "Windows non ha il codificatore MP4/H.264 (Media Foundation): nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative). I fotogrammi del video sono stati salvati come sequenza di PNG.":
    "Windows does not have the MP4/H.264 encoder (Media Foundation): on \"N\" editions you add it with the Media Feature Pack (Settings → Apps → Optional features). The video frames were saved as a PNG sequence.",
  "Manca la libreria H.264 di sistema (libopenh264): installa il pacchetto openh264/libopenh264 della tua distribuzione per salvare i video in MP4. I fotogrammi del video sono stati salvati come sequenza di PNG.":
    "The system H.264 library (libopenh264) is missing: install your distribution's openh264/libopenh264 package to save videos as MP4. The video frames were saved as a PNG sequence.",
  "Il motore non ha restituito un video AVI leggibile.": "The engine did not return a readable AVI video.",
  "Il video restituito dal motore non contiene fotogrammi.": "The video returned by the engine contains no frames.",
  "Nessun fotogramma da salvare nel video.": "No frames to save in the video.",
  "sd-server non ha restituito nessun video.": "sd-server returned no video.",
  "sd-server ha restituito un video vuoto.": "sd-server returned an empty video.",
  "Questo provider non è ancora supportato per la creazione di video.": "This provider is not yet supported for video creation.",
  "Il servizio non ha restituito l'identificatore del video.": "The service did not return the video identifier.",
  "Il servizio ha restituito un video vuoto.": "The service returned an empty video.",
  "Il servizio non ha restituito l'operazione del video.": "The service did not return the video operation.",
  "Il servizio non ha restituito nessun video.": "The service returned no video.",
  "Il video ricevuto dal servizio non è valido.": "The video received from the service is not valid.",
  "Il servizio non ha restituito l'indirizzo del video.": "The service did not return the video download address.",
  "L'indirizzo di download del video non appartiene a Google.": "The video download address does not belong to Google.",
  "Scegli o scarica un modello video dalla pagina Immagini e video.": "Choose or download a video model from the Images and video page.",
  "Questo modello non supporta la creazione di video.": "This model does not support video creation.",
  "L'ultimo fotogramma scelto non esiste più.": "The chosen last frame no longer exists.",
  "L'ultimo fotogramma deve essere un PNG o un JPEG.": "The last frame must be a PNG or a JPEG.",
  "Scegli un modello cloud per i video.": "Choose a cloud video model.",
  "OpenAI Sora non supporta l'ultimo fotogramma: toglilo oppure usa Google Veo o un modello locale.":
    "OpenAI Sora does not support a last frame: remove it or use Google Veo or a local model.",
  // Video: Modifica in locale e nel cloud (ADR 0040, fase 5)
  "Windows non ha Media Foundation per aprire questo video: nelle edizioni \"N\" si aggiunge con il Media Feature Pack (Impostazioni → App → Funzionalità facoltative).":
    "Windows does not have Media Foundation to open this video: on \"N\" editions you can add it via the Media Feature Pack (Settings → Apps → Optional features).",
  "Manca la libreria H.264 di sistema (libopenh264): installa il pacchetto openh264/libopenh264 della tua distribuzione per aprire e modificare i video MP4.":
    "The system H.264 library (libopenh264) is missing: install your distribution's openh264/libopenh264 package to open and edit MP4 videos.",
  "La cartella scelta non contiene fotogrammi PNG.": "The chosen folder contains no PNG frames.",
  "Il file non è un video AVI valido.": "The file is not a valid AVI video.",
  "Il video AVI non contiene fotogrammi.": "The AVI video contains no frames.",
  "Il video scelto non esiste più.": "The chosen video no longer exists.",
  "Il file video è più grande di 512 MB: usa una clip più corta.":
    "The video file is larger than 512 MB: use a shorter clip.",
  "Formato video non riconosciuto: usa un file MP4 (H.264), AVI oppure una cartella di fotogrammi PNG.":
    "Unrecognized video format: use an MP4 (H.264), AVI file, or a folder of PNG frames.",
  "Formato video non supportato: su Linux si possono modificare video MP4/MOV con codifica H.264, AVI MJPEG o cartelle di PNG.":
    "Unsupported video format: on Linux you can edit H.264 MP4/MOV videos, MJPEG AVI files, or PNG folders.",
  "Questo MP4 non usa H.264 (avcC): convertilo in MP4 H.264 oppure usa una cartella di fotogrammi PNG.":
    "This MP4 does not use H.264 (avcC): convert it to H.264 MP4 or use a folder of PNG frames.",
  "Non è stato possibile decodificare nessun fotogramma da questo video MP4.":
    "Could not decode any frames from this MP4 video.",
  "Il video non contiene fotogrammi leggibili.": "The video contains no readable frames.",
  "Il video scelto non contiene fotogrammi.": "The chosen video contains no frames.",
  "Scegli o scarica un modello Wan VACE (Modelli → Per modificare video) dalla pagina Immagini e video.":
    "Choose or download a Wan VACE model (Models → For editing video) from the Images and video page.",
  "Scarica Real-ESRGAN (Modelli → Per ingrandire) dalla pagina Immagini e video.":
    "Download Real-ESRGAN (Models → For upscaling) from the Images and video page.",
  "Scrivi come cambiare stile o contenuto del video.": "Write how to change the video's style or content.",
  "Scrivi come continuare il video.": "Write how to continue the video.",
  "Scegli il video da modificare.": "Choose the video to edit.",
  "Questo modello non supporta la modifica di video.": "This model does not support video editing.",
  "Questo modello non supporta la continuazione di video.": "This model does not support extending videos.",
  "L'ingrandimento dei video è disponibile solo in locale (con Real-ESRGAN).":
    "Video upscaling is only available locally (with Real-ESRGAN).",
  "Il seguito dal cloud è stato salvato da solo perché il PC non ha potuto unire i due MP4.":
    "The cloud continuation was saved on its own because this PC could not join the two MP4 files.",
  // Strumenti immagini e API locale (ADR 0040, fase 6)
  "La creazione e modifica di immagini non è disponibile qui.":
    "Creating and editing images is not available here.",
  "Nessun modello di immagini pronto: configuralo nella pagina Immagini e video.":
    "No image model is ready: configure one on the Images and video page.",
  "Manca il parametro \"prompt\" (descrizione dell'immagine).":
    "Missing parameter \"prompt\" (image description).",
  "Manca il parametro \"image\" (id di galleria come \"media:12\", immagine allegata o percorso in una cartella concessa).":
    "Missing parameter \"image\" (gallery id like \"media:12\", attached image, or path in a granted folder).",
  "Non c'è nessuna immagine recente in questa conversazione.":
    "There is no recent image in this conversation.",
  "L'immagine allegata non è leggibile.": "The attached image cannot be read.",
  "L'immagine allegata deve essere in formato PNG o JPEG.":
    "The attached image must be in PNG or JPEG format.",
  "Nessuna immagine è stata creata.": "No image was created.",
  "Dall'API locale si usano solo i modelli locali: i servizi cloud non sono disponibili via API.":
    "Only local models can be used from the local API: cloud services are not available via API.",
  "La maschera deve avere la stessa misura dell'immagine.":
    "The mask must have the same dimensions as the image.",
  "Il lavoro di generazione si è fermato.": "The generation job stopped.",
};

/** Testi con parti variabili: espressione → sostituzione, provate in ordine. */
export const CORE_PATTERNS_EN: [RegExp, string][] = [
  // Richieste di conferma e registro delle azioni
  [/^Elencare la cartella (.*)$/s, "List the folder $1"],
  [/^Leggere il file (.*)$/s, "Read the file $1"],
  [/^Ripristinare le cartelle: (.*)$/s, "Restore the folders: $1"],
  [/^Affidare a (.*?): (.*)$/s, "Hand over to $1: $2"],
  [/^Fermata dopo (\d+) minuti, la durata massima scelta\.$/s, "Stopped after $1 minutes, the chosen maximum duration."],
  [/^Esecuzione pianificata del (.*)$/s, "Scheduled run, $1"],
  [/^Il modello locale «(.*)» non è caricato: caricalo nella pagina Modelli\.$/s, "The local model “$1” is not loaded: load it in the Models page."],
  [
    /^L'agente usa il modello locale «(.*)», che non è caricato e non entra accanto agli altri: scaricane uno, oppure caricalo tu nella pagina Modelli\.$/s,
    "The agent uses the local model “$1”, which is not loaded and does not fit next to the others: unload one, or load it yourself in the Models page.",
  ],
  [
    /^Ci sono già (\d+) modelli locali caricati, il massimo che hai scelto: scaricane uno, o carica questo al posto degli altri\.$/s,
    "There are already $1 local models loaded, the maximum you chose: unload one, or load this one instead of the others.",
  ],
  [/^(.*) Con altri modelli caricati l'app tiene libero un margine per il sistema: scarica un altro modello, o carica questo al posto degli altri\.$/s, "$1 With other models loaded the app keeps a margin free for the system: unload another model, or load this one instead of the others."],
  [/^Cercare nei documenti: (.*)$/s, "Search the documents: $1"],
  [/^Caricare la skill «(.*)»$/s, "Load the skill “$1”"],
  [/^Server MCP «(.*)» saltato: usa il trasporto SSE, che l'app non supporta\.$/s, "MCP server “$1” skipped: it uses the SSE transport, which the app does not support."],
  [/^Server MCP «(.*)» saltato: manca il comando o l'indirizzo\.$/s, "MCP server “$1” skipped: the command or address is missing."],
  [/^Server MCP «(.*)»: completa nelle Impostazioni i valori di (.*)\.$/s, "MCP server “$1”: fill in the values of $2 in Settings."],
  [
    /^Comando \/(.*): le righe che eseguono comandi \(!`…`\) restano testo, l'app non le esegue\.$/s,
    "Command /$1: the lines that run commands (!`…`) stay as text, the app does not run them.",
  ],
  [/^File del plugin illeggibile \((.*?)\): (.*)$/s, "Unreadable plugin file ($1): $2"],
  [
    /^Nome del plugin non valido: «(.*)»\. (.*)$/s,
    "Invalid plugin name: “$1”. The manifest needs a name with only lowercase letters, digits and hyphens.",
  ],
  [
    /^Il plugin contiene skill con lo stesso nome di skill già installate: (.*)\. Eliminale o rinominale prima di installarlo\.$/s,
    "The plugin contains skills with the same name as installed skills: $1. Delete or rename them before installing it.",
  ],
  [/^Esiste già una skill di nome «(.*)»\.$/s, "A skill named “$1” already exists."],
  [
    /^Fai l'accesso al server MCP «(.*)»: Impostazioni → Server MCP → Modifica → Accedi\.$/s,
    "Sign in to the MCP server “$1”: Settings → MCP servers → Edit → Sign in.",
  ],
  [/^Accesso non concesso dal servizio: (.*)$/s, "Access not granted by the service: $1"],
  [/^Il servizio non ha dato i token \((.*?)\)\. (.*)$/s, "The service did not issue the tokens ($1). $2"],
  [
    /^Il servizio ha rifiutato la registrazione dell'app \((.*?)\)\. (.*)$/s,
    "The service refused to register the app ($1). $2",
  ],
  [
    /^Il server di autorizzazione indica un indirizzo non sicuro \(serve https:\/\/\): (.*)$/s,
    "The authorization server gives an unsafe address (https:// is required): $1",
  ],
  [/^Leggere «(.*)» della skill «(.*)»$/s, "Read “$1” of the skill “$2”"],
  [/^Nome della skill non valido: «(.*)»\. (.*)$/s, "Invalid skill name: “$1”. Use only lowercase letters, digits and hyphens (64 characters at most)."],
  [/^Esiste già una skill di nome «(.*)»: scegline un altro\.$/s, "A skill named “$1” already exists: choose another name."],
  [/^Il nome nello SKILL\.md \(«(.*)»\) non corrisponde alla cartella\.$/s, "The name in SKILL.md (“$1”) does not match the folder."],
  [/^Sessione (\d+) di (.*?), stato: (\w+)\.(.*)$/s, "Session $1 of $2, status: $3.$4"],
  [/^Ripristino non riuscito per:\n(.*)$/s, "Restore failed for:\n$1"],
  [/^Scrivere il file (.*) \((\d+) caratteri\)$/s, "Write the file $1 ($2 characters)"],
  [/^Creare il file audio (.*) \((\d+) caratteri da leggere\)$/s, "Create the audio file $1 ($2 characters to read)"],
  [/^Creato il file audio (.*) \((.*)\)\.$/s, "Created the audio file $1 ($2)."],
  [
    /^Il testo è troppo lungo: al massimo (\d+) caratteri \(circa 3-4 ore di parlato\)\.$/s,
    "The text is too long: at most $1 characters (about 3-4 hours of speech).",
  ],
  [/^Voce sconosciuta: (.*?)\. Le voci disponibili: (.*)\.$/s, "Unknown voice: $1. Available voices: $2."],
  [/^Modificare il file (.*)$/s, "Edit the file $1"],
  [/^Cercare sul web: (.*)$/s, "Search the web: $1"],
  [
    /^Leggere la pagina (.*) — indirizzo scritto dal modello, non da te né da una ricerca: controlla che non contenga dati dei tuoi file\.$/s,
    "Read the page $1 — an address written by the model, not by you or a search: check that it contains none of your files' data.",
  ],
  [/^Leggere la pagina (.*)$/s, "Read the page $1"],
  [/^Eseguire nel terminale \(in (.*?)\): (.*)$/s, "Run in the terminal (in $1): $2"],
  [/^Eseguire nel terminale: (.*)$/s, "Run in the terminal: $1"],
  [/^Usare «(.*)» del server MCP «(.*)»$/s, "Use “$1” from the MCP server “$2”"],
  [/^Elencare le risorse del server MCP «(.*)»$/s, "List the resources of the MCP server “$1”"],
  [/^Leggere una risorsa del server MCP «(.*)»$/s, "Read a resource of the MCP server “$1”"],
  [/^Usare lo strumento (.*)$/s, "Use the tool $1"],
  // Avvisi ed errori
  [
    /^L'agente ha fatto (\d+) passi, il massimo previsto, e si è fermato\. Rispondigli per farlo continuare\.$/s,
    "The agent took $1 steps, the maximum allowed, and stopped. Reply to make it continue.",
  ],
  [/^Lo strumento "(.*)" non è disponibile in questa conversazione\.$/s, 'The tool "$1" is not available in this conversation.'],
  [
    /^(.*) è fuori dalle cartelle concesse dall'utente: accesso negato\.$/s,
    "$1 is outside the folders granted by the user: access denied.",
  ],
  [/^Percorso non valido: (.*)$/s, "Invalid path: $1"],
  [/^Manca il parametro "(.*)"\.$/s, 'The parameter "$1" is missing.'],
  [/^Sito non trovato: (.*)$/s, "Site not found: $1"],
  [
    /^(.*) non è un sito pubblico: questo strumento non raggiunge il computer dell'utente né la sua rete locale\.$/s,
    "$1 is not a public site: this tool does not reach the user's computer or local network.",
  ],
  [/^Il sito ha risposto con un errore \((.*)\)\.$/s, "The site replied with an error ($1)."],
  [/^Lingua non disponibile: (.*)$/s, "Language not available: $1"],
  [/^Si aprono solo indirizzi web: (.*) non è ammesso\.$/s, "Only web addresses can be opened: $1 is not allowed."],

  // Errori meno frequenti
  [/^Manca la chiave API di (.*): inseriscila nella pagina Modelli\.$/s, "The API key for $1 is missing: enter it on the Models page."],
  [/^(.*) è un'immagine troppo grande \(massimo 5 MB\)\.$/s, "$1 is an image that is too large (5 MB at most)."],
  [
    /^(.*) non contiene testo leggibile \(un PDF fatto di sole immagini\?\)\.$/s,
    "$1 contains no readable text (a PDF made only of images?).",
  ],
  [
    /^Il servizio ha risposto con un errore \((.*?)\): (.*)\. Il modello potrebbe non essere più disponibile: premi «Aggiorna modelli» in Impostazioni → Provider cloud o scegline un altro\.$/s,
    "The service replied with an error ($1): $2. The model may no longer be available: press “Refresh models” in Settings → Cloud providers or choose another one.",
  ],
  [
    /^Il servizio ha risposto con un errore \((.*?)\): (.*)\. Controlla la chiave API\.$/s,
    "The service replied with an error ($1): $2. Check the API key.",
  ],
  [
    /^Il servizio ha risposto con un errore \((.*?)\): (.*)\. Troppe richieste o credito esaurito: riprova più tardi\.$/s,
    "The service replied with an error ($1): $2. Too many requests or credit used up: try again later.",
  ],
  [/^Il servizio ha risposto con un errore \((.*?)\): (.*)\.$/s, "The service replied with an error ($1): $2."],
  [/^La coda di riserva può avere al massimo (\d+) modelli\.$/, "The fallback queue can hold at most $1 models."],
  [/^Il servizio ha interrotto la risposta: (.*)$/s, "The service interrupted the reply: $1"],
  [/^nessuna risposta a «(.*?)» entro (\d+) secondi\.$/s, "no reply to “$1” within $2 seconds."],
  [/^nessuna risposta a «(.*?)»\.$/s, "no reply to “$1”."],
  [/^ha mandato un messaggio più grande di (\d+) MB\.$/s, "sent a message larger than $1 MB."],
  [
    /^Il backup è troppo grande da ripristinare \(più di (\d+) GB estratto\)\.$/s,
    "The backup is too large to restore (more than $1 GB once extracted).",
  ],
  [/^ha chiuso il flusso senza rispondere a «(.*?)»\.$/s, "closed the stream without replying to “$1”."],
  [/^non raggiungibile \((.*)\)\.$/s, "not reachable ($1)."],
  [/^risposta illeggibile \((.*)\)\.$/s, "unreadable reply ($1)."],
  [/^collegamento interrotto \((.*)\)\.$/s, "connection interrupted ($1)."],
  [
    /^ha risposto (.*?)\. Controlla le intestazioni \(per esempio il token in Authorization\), oppure scegli «Accesso dal browser \(OAuth\)» e fai l'accesso\.(.*)$/s,
    "replied $1. Check the headers (for example the token in Authorization), or choose “Sign in from the browser (OAuth)” and sign in.$2",
  ],
  [/^ha risposto (.*?)\. Controlla l'indirizzo\.(.*)$/s, "replied $1. Check the address.$2"],
  [/^ha risposto (.*?)\.(.*)$/s, "replied $1.$2"],
  [/^dati non validi: (.*)$/s, "invalid data: $1"],
  [/^versione GGUF (.*) non supportata$/s, "GGUF version $1 not supported"],
  [/^(.*) è già presente nella cartella dei modelli\.$/s, "$1 is already in the models folder."],
  [
    /^(.*): il file scaricato non corrisponde a quello pubblicato \(download rovinato\)\. È stato eliminato: riprova\.$/s,
    "$1: the downloaded file does not match the published one (damaged download). It was deleted: try again.",
  ],
  [/^generatore casuale di sistema: (.*)$/s, "system random generator: $1"],
  [/^portachiavi di sistema: (.*)$/s, "system keyring: $1"],
  [/^file del modello non leggibile: (.*)$/s, "model file not readable: $T1"],
  [/^il modello è diviso in (\d+) file e ne mancano (\d+)$/s, "the model is split into $1 files and $2 are missing"],
  [
    /^Il modello non entra: servono circa (.*) GB di VRAM e (.*) GB di RAM, liberi (.*) GB e (.*) GB\.$/s,
    "The model does not fit: it needs about $1 GB of VRAM and $2 GB of RAM, $3 GB and $4 GB free.",
  ],
  [
    /^Il modello non entra nella (VRAM|RAM): servono circa (.*) GB, liberi (.*) GB\.$/s,
    "The model does not fit in $1: it needs about $2 GB, $3 GB free.",
  ],
  [/^(.*) — indirizzo scritto dal modello, non da te né da una ricerca: controlla che non contenga dati dei tuoi file\.$/s,
    "$T1 — an address written by the model, not by you or a search: check that it contains none of your files' data."],
  [/^\n?\[Immagine allegata che questo modello non può vedere: (.*)\]$/s, "[Attached image this model cannot see: $1]"],
  [
    /^La cartella (.*) non è tra quelle concesse ai modelli: concedila prima nelle Impostazioni\.$/s,
    "The folder $1 is not among those granted to the models: grant it first in Settings.",
  ],
  [/^modello di embedding: risposta senza vettori$/s, "embedding model: reply without vectors"],
  [/^modello di embedding: numero di vettori sbagliato$/s, "embedding model: wrong number of vectors"],
  [/^modello di embedding: (.*)$/s, "embedding model: $1"],
  [
    /^Il backup viene da una versione più recente dell'app \((.*)\): aggiorna l'app prima di ripristinarlo\.$/s,
    "The backup comes from a newer version of the app ($1): update the app before restoring it.",
  ],
  [/^backup non riuscito: (.*)$/s, "backup failed: $1"],
  [/^Controllo degli aggiornamenti non riuscito: (.*)$/s, "Update check failed: $1"],
  [/^Download dell'aggiornamento non riuscito: (.*)$/s, "Update download failed: $1"],
  [/^Installazione dell'aggiornamento non riuscita: (.*)$/s, "Update installation failed: $1"],
  [/^backup rovinato: (.*)$/s, "damaged backup: $1"],
  [/^archivio rovinato: (.*)$/s, "damaged database: $1"],
  [/^archivio non valido: (.*)$/s, "invalid archive: $1"],
  [/^estrazione non riuscita: (.*)$/s, "extraction failed: $1"],
  [/^(.*): il file scaricato è più grande del previsto$/s, "$1: the downloaded file is larger than expected"],
  [
    /^(.*): il file scaricato non corrisponde a quello atteso \(download incompleto o alterato\)$/s,
    "$1: the downloaded file does not match the expected one (incomplete or altered download)",
  ],
  [/^llama\.cpp non è installato: manca (.*) in (.*)$/s, "llama.cpp is not installed: $1 is missing in $2"],
  [/^llama-server si è chiuso durante il caricamento \((.*?)\)\.(.*)$/s, "llama-server closed while loading ($1).$2"],
  [/^Impossibile avviare il server MCP «(.*?)» \((.*?)\): (.*)$/s, "Cannot start the MCP server “$1” ($2): $3"],
  // Server MCP «nome»: motivo[ Il server si è chiuso.][a capo, ultime righe di errore del server]
  [/^Server MCP «(.*?)»: (.*?) Il server si è chiuso\.(\n.*)?$/s, "MCP server “$1”: $T2 The server has closed.$3"],
  [/^Server MCP «(.*?)»: (.*?)(\n.*)?$/s, "MCP server “$1”: $T2$3"],
  [/^Strumento del server MCP «(.*)»\.$/s, "Tool of the MCP server “$1”."],
  [/^Lo strumento "(.*)" non è disponibile\.$/s, 'The tool "$1" is not available.'],
  [
    /^Il nome del preset è troppo lungo \(massimo (\d+) caratteri\)\.$/s,
    "The preset name is too long ($1 characters at most).",
  ],
  [/^Contenuto di (.*):$/s, "Contents of $1:"],
  [/^… e altri (\d+) elementi non mostrati\.$/s, "… and $1 more items not shown."],
  [/^(.*) è troppo grande per essere letto \((.*) MB\)\.$/s, "$1 is too large to read ($2 MB)."],
  [/^Non riesco a leggere il testo di (.*?): (.*)$/s, "Cannot read the text of $1: $T2"],
  [/^(.*) non è un file di testo \(o non è in UTF-8\)\.$/s, "$1 is not a text file (or is not UTF-8)."],
  [/^(.*) è una cartella, non un file\.$/s, "$1 is a folder, not a file."],
  [/^(.*) è troppo grande per essere modificato\.$/s, "$1 is too large to edit."],
  [
    /^old_text compare (\d+) volte nel file: aggiungi righe vicine per renderlo unico\.$/s,
    "old_text appears $1 times in the file: add nearby lines to make it unique.",
  ],
  [/^(.*) non è una cartella esistente\.$/s, "$1 is not an existing folder."],
  [
    /^Il comando ha superato il tempo massimo di (\d+) secondi ed è stato terminato\.$/s,
    "The command exceeded the time limit of $1 seconds and was terminated.",
  ],
  [/^Codice di uscita: (.*)$/s, "Exit code: $1"],
  [/^Creato (.*) \((\d+) caratteri\)\.$/s, "Created $1 ($2 characters)."],
  [/^Sostituito (.*) \((\d+) caratteri\)\.$/s, "Replaced $1 ($2 characters)."],
  [/^Modificato (.*)\.$/s, "Edited $1."],
  [/^Testo di (.*?):\n(.*)$/s, "Text of $1:\n$2"],
  [/^La cartella (.*) non esiste\.$/s, "The folder $1 does not exist."],
  [/^Impossibile avviare il comando: (.*)$/s, "Cannot start the command: $1"],
  [/^Il motore di ricerca ha risposto con un errore \((.*)\)\.$/s, "The search engine replied with an error ($1)."],
  [/^Nessun risultato per "(.*)"\.$/s, 'No results for "$1".'],
  [/^Risultati per "(.*)":$/s, 'Results for "$1":'],
  [/^La pagina non è testo \((.*)\): non posso leggerla\.$/s, "The page is not text ($1): it cannot be read."],
  [
    /^La pagina (.*) non contiene testo leggibile \(forse è costruita con JavaScript\)\.$/s,
    "The page $1 contains no readable text (perhaps it is built with JavaScript).",
  ],
  [/^Testo di (.*):$/s, "Text of $1:"],
  [/^impossibile aprire una porta per l'API locale: (.*)$/s, "cannot open a port for the local API: $1"],
  [/^Un altro nucleo è già attivo \(processo (\d+), porta (\d+)\)\.$/s, "Another core is already running (process $1, port $2)."],
  [/^Il nucleo senza interfaccia \(processo (\d+)\) non si è chiuso\.$/s, "The headless core (process $1) did not close."],
  [/^Ruolo del messaggio sconosciuto: "(.*)"\.$/s, 'Unknown message role: "$1".'],
  [/^Parte del messaggio non gestita: "(.*)"\.$/s, 'Unsupported message part: "$1".'],
  [
    /^Limite di spesa mensile raggiunto: spesi circa (.*) \$ su (.*) \$\. Puoi alzarlo in Impostazioni → Spesa cloud, o usare un modello locale\.$/s,
    "Monthly spending limit reached: about $$1 spent of $$2. You can raise it in Settings → Cloud spending, or use a local model.",
  ],
  [
    /^Limite di spesa per conversazione raggiunto: spesi circa (.*) \$ su (.*) \$\. Puoi alzarlo in Impostazioni → Spesa cloud, o continuare in una conversazione nuova\.$/s,
    "Per-conversation spending limit reached: about $$1 spent of $$2. You can raise it in Settings → Cloud spending, or continue in a new conversation.",
  ],

  // Contesto pieno e YaRN (ADR 0030)
  [
    /^Il contesto era pieno: (\d+) messaggi più vecchi sono stati riassunti, e il modello ora legge il riassunto al loro posto\.$/s,
    "The context was full: the $1 oldest messages were summarized, and the model now reads the summary instead.",
  ],
  [
    /^Il contesto era pieno: il modello non legge più i (\d+) messaggi più vecchi\.$/s,
    "The context was full: the model no longer reads the $1 oldest messages.",
  ],
  [
    /^La conversazione non entra più nel contesto del modello: servono (\d+) token, ne sono disponibili (\d+)\. Apri una nuova chat, ramifica da un messaggio precedente, scegli un altro comportamento a contesto pieno o ricarica il modello con più contesto\.$/s,
    "The conversation no longer fits in the model's context: it needs $1 tokens, $2 are available. Open a new chat, branch from an earlier message, choose another full-context behavior or reload the model with more context.",
  ],
  [
    /^L'ultimo messaggio, da solo, non entra nel contesto del modello: servono (\d+) token, ne sono disponibili (\d+)\. Accorcialo, togli qualche allegato o ricarica il modello con più contesto\.$/s,
    "The last message alone does not fit in the model's context: it needs $1 tokens, $2 are available. Shorten it, remove some attachments or reload the model with more context.",
  ],
  [
    /^Con YaRN il contesto arriva al massimo a (\d+) token per questo modello \((\d+)× il suo contesto nativo\): riducilo\.$/s,
    "With YaRN the context goes up to $1 tokens for this model ($2× its native context): reduce it.",
  ],
  // Trascrizione (ADR 0031)
  [/^Il modello di trascrizione non entra nella VRAM libera \(servono circa (.+) GB, liberi (.+) GB\)\. Trascrivi sul processore \(più lento\) oppure scarica un modello di chat\.$/s, "The transcription model does not fit in the free VRAM (it needs about $1 GB, $2 GB free). Transcribe on the processor (slower) or unload a chat model."],
  [/^(.*): formato audio non leggibile \((.*)\)\. Formati letti: MP3, M4A\/AAC, FLAC, OGG Vorbis, WAV\.$/s, "$1: unreadable audio format ($2). Formats read: MP3, M4A/AAC, FLAC, OGG Vorbis, WAV."],
  [/^(.*): nessuna traccia audio\.$/s, "$1: no audio track."],
  [/^(.*) è già scaricato\.$/s, "$1 is already downloaded."],
  // Voce in chat (ADR 0032)
  [/^La voce (.*) non è scaricata: scaricala da Impostazioni → Voce\.$/s, "The voice $1 is not downloaded: download it from Settings → Voice."],
  [/^Non riesco ad aprire il microfono: (.*)$/s, "Cannot open the microphone: $1"],
  [/^Non riesco ad aprire l'altoparlante: (.*)$/s, "Cannot open the speaker: $1"],
  [/^sherpa-onnx non si carica: (.*)$/s, "sherpa-onnx does not load: $1"],
  [/^(.*): nel file non c'è parlato\.$/s, "$1: there is no speech in the file."],
  [/^parakeet-cli si è chiuso con un errore \((.*?)\)\.\n?(.*)$/s, "parakeet-cli closed with an error ($1).\n$2"],
  [/^parakeet-cli non ha finito il pezzo entro (\d+) minuti\.$/s, "parakeet-cli did not finish the part within $1 minutes."],
  // Companion sul desktop (ADR 0033)
  [/^Manca il file (.*)\.$/s, "The file $1 is missing."],
  [/^Il file (.*) è troppo grande \(al massimo (\d+) MB\)\.$/s, "The file $1 is too big (at most $2 MB)."],
  [/^Percorso non valido nel personaggio: (.*)$/s, "Invalid path in the character: $1"],
  [/^L'immagine di «(.*)» \((.*)\) non è PNG, GIF, WebP, SVG o JPEG\.$/s, "The image of “$1” ($2) is not PNG, GIF, WebP, SVG or JPEG."],
  [/^L'immagine (.*) è troppo grande \(al massimo 20 MB\)\.$/s, "The image $1 is too big (at most 20 MB)."],
  [/^Stato sconosciuto: «(.*)»\.$/s, "Unknown state: “$1”."],
  [/^Il modello 3D del personaggio \((.*)\) non è un file \.vrm\.$/s, "The character's 3D model ($1) is not a .vrm file."],
  [/^Espressione del modello non valida per «(.*)»\.$/s, "Invalid model expression for “$1”."],
  [/^Nome di emozione non valido: «(.*)» \(lettere, cifre, - e _, fino a 24\)\.$/s, "Invalid emotion name: “$1” (letters, digits, - and _, up to 24)."],
  [/^companion\.json non valido: (.*)$/s, "Invalid companion.json: $1"],
  [/^esportazione non riuscita: (.*)$/s, "export failed: $1"],
  [/^Manca la cartella (.*)\.$/s, "The folder $1 is missing."],
  [/^La scorciatoia «(.*)» non si può usare: forse la usa già un altro programma\.$/s, "The shortcut “$1” cannot be used: maybe another program already uses it."],
  [/^Le catture nel contesto vanno da 1 a (\d+)\.$/s, "Captures in the context go from 1 to $1."],
  [/^Lo schermo è in pausa fino alle (.*): l'utente ha chiesto di non guardare\.$/s, "The screen is paused until $1: you asked it not to look."],
  [/^Cattura non fatta: sullo schermo c'è un programma escluso \((.*)\)\.$/s, "No capture made: an excluded program is on the screen ($1)."],
  [/^Cattura non fatta: una finestra sullo schermo ha nel titolo una parola esclusa \((.*)\)\.$/s, "No capture made: a window on the screen has an excluded word in its title ($1)."],
  [/^La memoria è piena \((\d+) ricordi\): dimentica qualcosa prima di ricordare altro\.$/s, "The memory is full ($1 memories): forget something before remembering more."],
  [/^Non c'è nessun ricordo #(\d+)\.$/s, "There is no memory #$1."],
  // Immagini e video (ADR 0040)
  [/^(.*) non è ancora scaricato: scaricalo dalla pagina Immagini e video\.$/s, "$1 is not downloaded yet: download it from the Images and video page."],
  [/^Il modello di immagini non entra nella VRAM libera \(servono circa (.+) GB, liberi (.+) GB\)\. Puoi liberare la GPU scaricando i modelli di chat finché il lavoro dura, oppure spostare parti sulla RAM \(più lento\)\.$/s, "The image model does not fit in the free VRAM (it needs about $1 GB, $2 GB free). You can free the GPU by unloading the chat models while the job runs, or move parts to RAM (slower)."],
  [/^Il modello di immagini non entra nella VRAM libera \(servono circa (.+) GB, liberi (.+) GB\)\. Puoi spostare parti sulla RAM \(più lento\) o fare un'immagine più piccola\.$/s, "The image model does not fit in the free VRAM (it needs about $1 GB, $2 GB free). You can move parts to RAM (slower) or make a smaller image."],
  [/^sd-server non ha creato l'immagine: (.*)$/s, "sd-server did not create the image: $1"],
  [/^sd-server si è chiuso a metà del lavoro, forse per memoria finita: prova un'immagine più piccola, libera la GPU o sposta parti sulla RAM\.\n(.*)$/s, "sd-server closed in the middle of the job, probably out of memory: try a smaller image, free the GPU or move parts to RAM.\n$1"],
  [/^release di stable-diffusion\.cpp inattesa: (.*)$/s, "unexpected stable-diffusion.cpp release: $1"],
  [/^Scegli un file (.+)\.$/s, "Choose a $1 file."],
  [/^(.*) non sa fare questo lavoro: scegline un altro\.$/s, "$1 can't do this job: choose another one."],
  [/^Per ingrandire questa immagine servono circa (.+) GB di RAM libera e ce ne sono (.+) GB: chiudi qualche programma o ingrandisci un'immagine più piccola\.$/s, "Upscaling this image needs about $1 GB of free RAM and there are $2 GB: close some programs or upscale a smaller image."],
  [/^L'immagine è troppo grande: al massimo (\d+) pixel per lato\.$/s, "The image is too large: at most $1 pixels per side."],
  [/^sd-cli non ha ingrandito l'immagine \((.*)\)\.\n(.*)$/s, "sd-cli did not upscale the image ($1).\n$2"],
  // Immagini: servizi cloud (ADR 0040, fase 3)
  [/^Il servizio ha rifiutato la richiesta \((.*)\): (.*)$/s, "The service refused the request ($1): $2"],
  [/^Il servizio ha rifiutato la richiesta \((.*)\)\.$/s, "The service refused the request ($1)."],
  [/^Il servizio ha rifiutato la richiesta: (.*)$/s, "The service refused the request: $1"],
  [/^Il servizio non ha restituito un'immagine: (.*)$/s, "The service did not return an image: $1"],
  // Video: Crea in locale e nel cloud (ADR 0040, fase 4)
  [/^sd-server non ha creato il video: (.*)$/s, "sd-server did not create the video: $1"],
  [/^video di sd-server non valido: (.*)$/s, "invalid video from sd-server: $1"],
  [/^Il servizio non ha creato il video \((.*)\)\.$/s, "The service did not create the video ($1)."],
  [/^(.*) crea video solo dal testo: togli l'immagine di partenza o scegli Wan 2\.2 TI2V 5B\.$/s, "$1 creates videos from text only: remove the starting image or choose Wan 2.2 TI2V 5B."],
  [/^(.*) non supporta l'ultimo fotogramma: toglilo o scegli Wan 2\.2 TI2V 5B\.$/s, "$1 does not support a last frame: remove it or choose Wan 2.2 TI2V 5B."],
  // Video: Modifica (ADR 0040, fase 5)
  [
    /^Per ingrandire questo video servono circa (.+) GB di RAM libera e ce ne sono (.+) GB: chiudi qualche programma o scegli ×2\.$/s,
    "Upscaling this video needs about $1 GB of free RAM and there are $2 GB: close some programs or choose ×2.",
  ],
  [/^Impossibile aprire questo video con Media Foundation: (.*)$/s, "Could not open this video with Media Foundation: $1"],
  [/^Questo formato video non è decodificabile su questo PC: (.*)$/s, "This video format cannot be decoded on this PC: $1"],
  // Strumenti immagini e API locale (ADR 0040, fase 6)
  [
    /^Creare un'immagine con (.*?) \(invia immagine e descrizione al cloud\): (.*)$/s,
    "Create an image with $1 (sends image and prompt to the cloud): $2",
  ],
  [
    /^Creare un'immagine con (.*?) \(invia la descrizione al cloud\): (.*)$/s,
    "Create an image with $1 (sends prompt to the cloud): $2",
  ],
  [/^Creare un'immagine: (.*)$/s, "Create an image: $1"],
  [
    /^Modificare l'immagine (.*?) con (.*?) \(invia immagine e descrizione al cloud\): (.*)$/s,
    "Edit image $1 with $2 (sends image and prompt to the cloud): $3",
  ],
  [/^Modificare l'immagine (.*?): (.*)$/s, "Edit image $1: $2"],
  [
    /^Creata l'immagine media:(\d+) \((\d+)×(\d+), modello: (.*?)\)\. L'immagine è già visibile in chat e salvata in galleria\.$/s,
    "Created image media:$1 ($2×$3, model: $4). The image is already visible in chat and saved in the gallery.",
  ],
  [
    /^Modificata l'immagine media:(\d+) \((\d+)×(\d+), modello: (.*?)\)\. L'immagine è già visibile in chat e salvata in galleria\.$/s,
    "Edited image media:$1 ($2×$3, model: $4). The image is already visible in chat and saved in the gallery.",
  ],
  [
    /^Immagine salvata in galleria \(media:(\d+)\)\. L'immagine è già visibile in chat\.$/s,
    "Image saved in the gallery (media:$1). The image is already visible in chat.",
  ],
  [
    /^Lo strumento "(.*?)" non è disponibile: installa stable-diffusion\.cpp e un modello di immagini \(oppure scegli un servizio cloud\) nella pagina Immagini e video\.$/s,
    "The tool \"$1\" is not available: install stable-diffusion.cpp and an image model (or choose a cloud service) on the Images and video page.",
  ],
  [
    /^media:(\d+) è un video, non un'immagine\.$/s,
    "media:$1 is a video, not an image.",
  ],
  [
    /^Immagine "(.*?)" non trovata: usa un id di galleria \(media:<id>\), "latest", il nome di un'immagine allegata in chat o un file dentro le cartelle concesse\.$/s,
    "Image \"$1\" not found: use a gallery id (media:<id>), \"latest\", the name of an image attached in chat, or a file inside granted folders.",
  ],
  [
    /^Formato "(.*?)" non valido: usa "square", "portrait", "landscape", una proporzione \(es\. "16:9"\) oppure "LxA" tra 64 e 4096\.$/s,
    "Invalid format \"$1\": use \"square\", \"portrait\", \"landscape\", an aspect ratio (e.g. \"16:9\"), or \"WxH\" between 64 and 4096.",
  ],
];
