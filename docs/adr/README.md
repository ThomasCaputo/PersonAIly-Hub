# Decisioni di architettura (ADR)

Ogni file registra **una** decisione tecnica: il contesto, la scelta, le alternative
scartate e le conseguenze. Una decisione non si riscrive: se cambia, si aggiunge un nuovo
ADR che sostituisce il precedente.

| N. | Decisione | Stato |
|---|---|---|
| [0001](0001-stack-tauri-typescript.md) | App desktop con Tauri, React e TypeScript | Accettata |
| [0002](0002-motore-locale-llama-server.md) | Modelli locali tramite `llama-server` come processo separato | Accettata |
| [0003](0003-collocazione-memoria.md) | Modello e cache KV in una sola memoria; KV a `q8_0` | Accettata, misurata e realizzata |
| [0004](0004-nucleo-condiviso-api-locale.md) | Nucleo unico con API locale per app e VS Code | Accettata e realizzata |
| [0005](0005-provider-cloud.md) | Provider cloud: due famiglie di API, chiavi nel portachiavi | Accettata; compatibile OpenAI provato con una chiave vera, Anthropic ancora da provare |
| [0006](0006-download-modelli.md) | Download dei modelli da Hugging Face: file `.part`, ripresa, impronta | Accettata e provata |
| [0007](0007-strumenti-e-permessi.md) | Strumenti e permessi: il nucleo esegue, l'utente conferma | Accettata e provata; Anthropic solo con test automatici; integrata dalla 0011 |
| [0008](0008-agenti-e-terminale.md) | Agenti: sessioni nel nucleo, terminale con permessi, registro delle azioni | Accettata e provata con un modello locale |
| [0009](0009-mcp.md) | MCP: server stdio avviati con la sessione, strumenti in classe "esecuzione" | Accettata e provata con un server di prova |
| [0010](0010-api-locale-e-vscode.md) | API locale con axum, file di blocco, estensione VS Code con diff | Accettata e provata con un modello locale e VS Code |
| [0011](0011-revisione-sicurezza-e-prestazioni.md) | Revisione di sicurezza e prestazioni; protezioni che l'utente può spegnere | Accettata e realizzata |
| [0012](0012-lingue-interfaccia.md) | Lingue dell'interfaccia: italiano e inglese, testo italiano come chiave | Accettata e realizzata nell'app e nell'estensione VS Code |
| [0013](0013-nucleo-in-area-di-notifica.md) | Nucleo nell'area di notifica: l'interfaccia si chiude, il modello resta | Accettata e provata in sviluppo |
| [0014](0014-modelli-locali-varianti-visione-download.md) | Modelli locali: varianti di llama.cpp, immagini (mmproj), modelli divisi, più download, scaricamento per inattività | Accettata; immagini e modelli divisi solo con test automatici |
| [0015](0015-punti-di-ripristino-agenti.md) | Punti di ripristino degli agenti: foto git in un repository separato | Accettata e provata con un modello locale |
| [0016](0016-collocazione-ibrida.md) | Collocazione ibrida GPU + CPU, solo come scelta esplicita (LO-10) | Accettata e misurata |
| [0017](0017-rag-locale.md) | Documenti consultabili: embedding con un secondo llama-server sulla CPU, indice in SQLite | Accettata; provata senza un vero modello di embedding |
| [0018](0018-deleghe-tra-agenti.md) | Agenti che delegano ad altri agenti in sessioni figlie (AG-8) | Accettata e provata con un modello locale |
| [0019](0019-rami-e-completamento-in-linea.md) | Rami della conversazione; completamento del codice in linea in VS Code (VS-6) | Accettata; completamento in linea da provare con un modello per il codice |
| [0020](0020-aggiornamenti-backup-registro.md) | Aggiornamento automatico firmato, backup dei dati, registro diagnostico | Accettata; aggiornamento da provare con la prima release firmata |
| [0021](0021-completamento-1-0-0.md) | Ultimi lavori per la 1.0.0: agenti con percorsi relativi, prompt caching, MCP via HTTP e risorse, primo avvio, accessibilità, divisione del nucleo, firma Authenticode | Accettata; da provare dal vivo |
| [0022](0022-mcp-in-chat.md) | Server MCP anche in chat: scelta per conversazione, server accesi tra un messaggio e l'altro | Accettata e provata con un modello locale |
| [0023](0023-skill.md) | Skill: cartelle con SKILL.md, caricate dal modello quando servono | Accettata e provata con un modello locale |
| [0024](0024-oauth-mcp.md) | Accesso OAuth dal browser ai server MCP remoti (scoperta, registrazione dinamica, PKCE) | Accettata; da provare con un account vero |
| [0025](0025-prompt-mcp.md) | Prompt dei server MCP come comandi `/` in chat | Accettata e provata con un server pubblicato |
| [0026](0026-plugin.md) | Plugin nel formato di Claude Code: skill, server MCP, agenti e comandi in un pacchetto | Accettata; da provare con un plugin pubblicato |
| [0027](0027-modelli-di-riserva.md) | Modelli di riserva: code di modelli cloud (predefinita e per chat o agente) da provare quando quello scelto dà errore | Accettata; da provare con un servizio vero |
| [0028](0028-agenti-pianificati.md) | Agenti pianificati: il modello si carica all'ora stabilita e se ne va a lavoro finito; senza nessuno a confermare, ciò che chiederebbe conferma si rifiuta | Accettata e provata con un modello locale; notifiche e avvio con Windows solo con test automatici |
| [0029](0029-piu-modelli-locali.md) | Più modelli locali insieme (un `llama-server` per modello, un principale), agenti con un modello proprio e deleghe in parallelo | Accettata e provata con due modelli locali; interfaccia solo con test automatici |
| [0030](0030-contesto-pieno-e-yarn.md) | Contesto oltre il nativo con YaRN (fino a 2×) e comportamento a contesto pieno scelto per chat: dimentica, riassumi o fermati | Accettata e provata con modelli locali; interfaccia solo con test automatici |
| [0031](0031-trascrizione-audio.md) | Trascrizione di file audio con `whisper-server` avviato quando serve, audio decodificato nel nucleo senza ffmpeg, testo come allegato o file `.txt`/`.srt`, pagina Trascrizione | Realizzata (29-11-2026) |
| [0032](0032-voce-in-chat.md) | Voce in chat: premi e parla con Whisper, risposte lette con le voci di Windows o con sherpa-onnx e voci Piper; audio nel nucleo | Realizzata (29-11-2026) |
| [0033](0033-companion-desktop.md) | Companion sul desktop: finestra trasparente con avatar VRM o 2D, agente con conversazione continua, vista dello schermo con pausa decisa dall'utente, iniziativa regolabile | Accettata; fasi 1-3 (finestra, avatar 2D, personaggi importabili, conversazione e voce, vista dello schermo) 4 (iniziativa, promemoria, memoria dei personaggi, scheda) e 5 (avatar VRM) realizzate |
| [0034](0034-modelli-e-usi-della-trascrizione.md) | Trascrizione: catalogo di modelli più ampio con etichette, un modello per uso (file, chat, traduzione, voce), Parakeet v3 con `parakeet-cli` di whisper.cpp, VAD acceso di base | Realizzata (29-11-2026), provata sulla CPU e sulla GPU |
| [0035](0035-corsia-della-voce.md) | Corsia della voce: la dettatura non aspetta la coda dei file e usa Parakeet in memoria con sherpa-onnx sul processore; gli allegati in chat passano davanti ai file | Realizzata (30-11-2026); da provare nell'app con il modello scaricato |
| [0036](0036-memoria.md) | Memoria a lungo termine: una generale per tutti i modelli e una per ogni personaggio del companion, strumenti `remember`/`forget`/`recall` senza conferma ma visibili, ricordi nel prompt entro un limite | Realizzata (01-12-2026) |
| [0037](0037-file-di-supporto-dei-modelli.md) | File di supporto dei modelli riconosciuti dai metadati e abbinati al modello: visione, teste MTP (accese di base), modelli bozza, LoRA | Realizzata (02-12-2026); MTP provato con Gemma 4 12B (da 37 a 66-76 token/s), bozza e LoRA solo con test automatici |
| [0038](0038-aggiornamento-llama-cpp.md) | Aggiornamento di llama.cpp dall'app: controllo dell'ultima release su GitHub, impronte di GitHub, build nuova accanto alla vecchia | Realizzata (02-12-2026); download e installazione della v1.1.0 provati, pulsante da provare nell'app |
| [0039](0039-sintesi-vocale-in-file.md) | Sintesi vocale in file: pagina "Sintesi vocale", testo o file `.txt`/`.md` in MP3 (Media Foundation) o WAV, coda su un thread suo, strumento `create_audio` con conferma, `POST /v1/audio/speech` nell'API locale | Realizzata (02-12-2026); MP3 di Windows provato con una voce di Windows, pagina da provare nell'app |
| [0040](0040-immagini-e-video.md) | Immagini e video: pagina "Immagini e video" per creare e modificare foto e video con stable-diffusion.cpp in locale o con i servizi cloud (OpenAI, Google), video con Media Foundation senza ffmpeg, strumenti `create_image`/`edit_image` e API locale `/v1/images/*` | Realizzata in 6 fasi (13-12-2026); fasi 1–2 provate dal vivo, fasi 3–6 da provare dal vivo con modelli e chiavi vere |
| [0041](0041-riorganizzazione-interfaccia.md) | Riorganizzazione dell'interfaccia: sidebar a 4 gruppi collassabile, layout a colonne parallele adattivo, `InfoTip` (`ⓘ`), hub *Modelli e motori* e *Conoscenza e estensioni*, Chat con ispettore strumenti/riserva e Companion con caricamento automatico del modello e avvio in tray | Realizzata (16-12-2026) |
