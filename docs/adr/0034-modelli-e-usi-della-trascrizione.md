# 0034 — Più modelli per la trascrizione, un modello per uso, Parakeet e VAD

**Stato:** accettata e realizzata (29-11-2026). Estende la trascrizione
dell'[ADR 0031](0031-trascrizione-audio.md). Le verifiche e le misure sono in "Esito delle
verifiche"; da lì viene il modello proposto di base, Parakeet. L'uso Voce e l'ordine della coda sono
precisati dall'[ADR 0035](0035-corsia-della-voce.md).

## Contesto

L'ADR 0031 propone tre modelli Whisper (large-v3-turbo, la sua versione q5_0, large-v3) e
ne usa uno solo per tutto. Provandola, l'utente ha osservato che un turbo non è il migliore
in ogni caso, e ha chiesto più scelta, un modo per dire a cosa serve ogni modello e motori
migliori, se ci sono. Fatti raccolti il 29-11-2026:

- **I modelli turbo non traducono.** Il README di OpenAI dice che turbo "is not trained for
  translation tasks" e che, con la traduzione chiesta, restituisce la lingua originale.
  Nella pagina Trascrizione la traduzione era offerta con turbo come modello consigliato.
  Ora la pagina lo segnala (vedi l'ADR 0031), ma per tradurre serve un altro modello.
- **Velocità sulla CPU, misurata.** large-v3-turbo-q5_0 con whisper.cpp b5907 sull'i5-14400F,
  3 min 44 s di parlato italiano (voce sintetica di Windows): 148 s con 8 thread, 169 s con
  6. Quindi circa 1,5 volte il tempo reale: due ore di audio richiedono circa 80 minuti.
  Gli 8 thread scelti dall'ADR 0031 restano i migliori. La qualità è buona, con qualche
  errore ("però" scritto "per A al quadrato").
- **Classifica Open ASR in italiano** (errore sulle parole, più basso è meglio; dati
  raccolti da un riassunto della classifica, da ricontrollare quando si realizza):
  large-v3 4,51; Parakeet TDT 0.6B v3 4,6-4,7; Canary 1B v2 4,8; large-v3-turbo 5,43. In
  cima ci sono modelli molto più grandi (Voxtral Small 24B 3,42, omniASR-LLM 7B 3,61).
- **Parakeet TDT 0.6B v3** (NVIDIA): 25 lingue europee, italiano compreso, con i tempi
  delle parole. È un modello a trasduttore, non a decoder come Whisper: è molto più veloce
  e di solito non inventa frasi sul silenzio. Non traduce. **La build b5907 di whisper.cpp,
  già installata dall'app, contiene `parakeet-cli.exe` e `parakeet.dll`** (verificato
  nella cartella della build CPU). È solo un programma a riga di comando, senza server: le
  sue opzioni sono `-m`, `-f`, `-t`, `--no-gpu`, `-ps` (segmenti), `-otxt`, e legge da solo
  flac, mp3, ogg e wav. Il modello che si aspetta si chiama `ggml-parakeet-tdt-0.6b-v3.bin`.
- **VAD:** `whisper-server` ha `--vad` e `--vad-model` (un modello Silero di circa 1 MB).
  Toglie le parti senza voce prima di trascrivere: meno frasi inventate su musica e rumore,
  file con pause lunghe più veloci. Oggi l'app salta solo i pezzi di silenzio quasi totale.

## Decisione

### Il catalogo dei modelli

Un catalogo **mirato**, scritto nel codice con dimensione e impronta come oggi. Ogni voce ha
le sue **etichette**: lingue, se traduce, velocità, memoria, se è adatta al processore.

| Modello | Motore | Traduce | Per che cosa |
|---|---|---|---|
| small, small-q5_1 | Whisper | sì | veloce e leggero, voce su PC modesti |
| medium, medium-q5_0 | Whisper | sì | traduzione con meno memoria di large-v3 |
| large-v3, large-v3-q5_0 | Whisper | sì | qualità massima e traduzione (q5_0 per il processore) |
| large-v3-turbo, -q8_0, -q5_0 | Whisper | **no** | trascrizione veloce in 99 lingue |
| Parakeet TDT 0.6B v3 (q8_0) | Parakeet (whisper.cpp) | **no** | trascrizione in 25 lingue europee, la più veloce: proposto di base |

Restano fuori tiny e base (troppo imprecisi per l'uso vero) e le altre compressioni.
Resta "Aggiungi un file…" per i modelli `ggml-….bin` che l'utente ha già.

### Un modello per uso

Nella pagina Trascrizione si sceglie un modello per ciascun **uso**:

- **File**: la coda della pagina Trascrizione;
- **Allegati in chat**: di base come File;
- **Traduzione**: si usa al posto degli altri quando "Traduci in inglese" è acceso. Si
  possono scegliere solo modelli che traducono;
- **Voce** (quando arriverà l'[ADR 0032](0032-voce-in-chat.md)): conta la velocità, di
  base il più veloce tra quelli scaricati.

Di base l'app propone il modello adatto al PC: con una GPU NVIDIA quello più preciso che
entra nella VRAM, sul processore quello più veloce a parità di qualità. La scelta di base
si fissa dopo le misure (vedi in fondo), non prima. Se per un uso manca un modello adatto,
per esempio la traduzione senza un modello che traduce, l'errore lo dice e indica quale
scaricare. Il server si riavvia quando cambia modello, come già fa quando cambia la
configurazione. Le impostazioni vecchie (un solo `model`) diventano il modello di File.

### Parakeet con whisper.cpp

- Si usa `parakeet-cli` della **stessa build** di whisper.cpp: nessun motore in più da
  scaricare. Va un pezzo alla volta come Whisper, con l'avanzamento, l'interruzione e i
  tempi sommati per il `.srt`. Il modello si carica a ogni pezzo perché non c'è un server,
  ma 0,6 miliardi di parametri si caricano in fretta (da misurare).
- La lingua non si sceglie: Parakeet la riconosce da solo tra le sue 25. Con una lingua
  fissata fuori da quelle 25, o con la traduzione accesa, l'interfaccia lo dice.
- Passa dallo stesso controllo della VRAM della 0031 quando lavora sulla GPU.

### VAD

- **Acceso di base** per Whisper, con un'opzione per spegnerlo. Il modello Silero si
  scarica insieme al primo modello Whisper, con impronta, in `models/whisper/`.
- Il salto dei pezzi di silenzio totale della 0031 resta: costa niente.
- Per Parakeet non serve, se le prove confermano che non inventa frasi sul silenzio.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| faster-whisper (CTranslate2) | Richiede Python e le sue librerie: un ambiente intero da portarsi dietro, contro un eseguibile già installato |
| Parakeet con sherpa-onnx | sherpa-onnx arriva con la voce (ADR 0032). Con whisper.cpp Parakeet si ha subito e senza un motore in più; si potrà riconsiderare quando sherpa-onnx sarà installato comunque |
| Voxtral Small 24B, omniASR-LLM 7B e simili | Migliori in classifica, ma da 7 a 30 miliardi di parametri: occuperebbero la VRAM dei modelli di chat. Voxtral potrà arrivare più avanti come allegato audio per i modelli che lo leggono (già nell'ADR 0031) |
| Qwen3-ASR | Non si è trovata conferma dell'italiano né un motore pronto per Windows |
| Canary 1B v2 | Traduce, ma serve NeMo o sherpa-onnx; large-v3 copre già la traduzione |
| Tutti i modelli Whisper (oltre 20) | Molte voci quasi uguali; tiny e base sono troppo imprecisi |
| Un solo modello con le sole etichette | L'utente vuole scegliere l'uso; e la traduzione ha comunque bisogno di un modello diverso da turbo |

## Conseguenze

- Le impostazioni della trascrizione cambiano forma (un modello per uso) e si convertono
  dalle vecchie al primo avvio.
- Un secondo modo di lanciare whisper.cpp (`parakeet-cli` per pezzo, accanto a
  `whisper-server`), con il suo modo di leggere il risultato.
- Più voci nel catalogo, ognuna con le sue impronte da tenere aggiornate.

## Esito delle verifiche (29-11-2026)

Prove con whisper.cpp b5907 (build CPU e CUDA) sull'i5-14400F e sulla RTX 3060, con parlato
italiano sintetizzato con la voce Elsa di Windows: 3 min 44 s, poi lo stesso con in mezzo
40 s di silenzio e 40 s di rumore (5 min 4 s), poi 11 min 12 s.

1. **Il modello Parakeet** è in `ggml-org/parakeet-GGUF` su Hugging Face (licenza del
   repository MIT; il modello di NVIDIA è CC-BY-4.0). Nel catalogo c'è la q8_0
   (668.757.119 byte); ci sono anche f16, f32, q4_k e q4_0. **`parakeet-cli` della build
   CUDA usa la GPU** (trova la 3060 e carica `ggml-cuda.dll`); con `-ng` resta sul processore.
2. **Tempi dei segmenti:** con `-ps` il programma dà un solo segmento per tutto il file,
   ma stampa ogni parola con inizio e fine in centesimi di secondo. L'app ricostruisce i
   segmenti dei sottotitoli dalle parole: si va a capo alla fine di una frase, dopo una
   pausa di più di un secondo o dopo 8 secondi. Legge **solo file**, non da stdin: il pezzo
   WAV va in `tmp/` nella cartella dati e si cancella appena finito, anche se si ferma.
   Se l'app si chiude di colpo a metà pezzo, il file lo cancella la manutenzione appena
   l'app riparte, con la coda libera (aggiunto il 30-11-2026).
   Un pezzo da 10 minuti va bene (provato con 11 min 12 s, testo completo).
3. **Velocità** (11 min 12 s di audio): Parakeet q8_0 in **60 s sul processore** e in
   **12 s sulla GPU**; turbo-q5_0 in 34 s sulla GPU (con il VAD) e sul processore a circa
   1,5 volte il tempo reale (148 s per 3 min 44 s). La **qualità** è la stessa sui due:
   tutti e due scrivono "ha stata" e "per A al quadrato" al posto di "è stata" e "però",
   errori che vengono dalla pronuncia della voce sintetica. Perciò il modello **proposto di
   base è Parakeet**, sulla GPU e sul processore; turbo resta per le lingue fuori dalle 25.
4. **VAD:** il modello è `ggml-silero-v6.2.0.bin` (885.098 byte) di `ggml-org/whisper-vad`.
   Sull'audio con silenzio e rumore turbo **senza VAD inventa due volte "Grazie a tutti."**,
   con il VAD no, e va più veloce (146 s invece di 201). I tempi del `.srt` restano quelli
   del file originale (il parlato dopo gli 80 s vuoti riparte a 3:12, come nell'audio).
5. Dimensioni e impronte dei modelli del catalogo prese dall'API di Hugging Face.
6. **Parakeet non inventa frasi** né sul silenzio né sul rumore: sull'audio misto ha dato
   solo il parlato.

**Errore occasionale sulla GPU** (visto dall'utente il 29-11-2026 su un mp3 di 1 h 47 min,
al nono pezzo su 11): `parakeet-cli` si è chiuso con "CUDA error: device not ready" mentre
prendeva memoria sulla GPU, e il lavoro è andato perso tutto. Non si ripete a comando
(25 lanci di fila senza errori). Ora un pezzo non riuscito si riprova una volta dopo
2 secondi e, se lavorava sulla GPU e fallisce ancora, si rifà sul processore; il pezzo dopo
torna sulla GPU. Vale anche per Whisper. Dal 30-11-2026 `parakeet-cli` ha anche un tempo
massimo di 30 minuti per pezzo (10 minuti di audio richiedono circa un minuto sul
processore): se si blocca, il pezzo si riprova come per un errore, invece di fermare la coda.

**Registrazioni di conferenze** (prova dell'utente del 29-11-2026: due file AAC di quasi due
ore, microfoni lontani e sala con eco). Su 4 minuti dello stesso file Parakeet dà un testo
confuso ma vicino al parlato; turbo-q5_0 entra in un giro e ripete "no, no, no" o "Grazie a
tutti", con o senza VAD, e anche senza il testo precedente come contesto (`-mc 0`) e con la
ricerca a fascio (`-bs 5`). Pezzi più corti non aiutano Parakeet (919 parole sui primi 10
minuti in un pezzo, 977 in pezzi da 2 minuti, 961 da 30 secondi), e il volume è normale
(-20 dBFS). Il limite è l'audio: su registrazioni così Parakeet resta il modello da usare.
Da qui due correzioni: nel `.txt` si va a capo a fine frase o dopo 3 secondi di pausa, non
a ogni segmento (su questo file 445 righe invece di 1143, di cui 187 di una o due parole), e
i `<unk>` di Parakeet si tolgono.

Altri dettagli della realizzazione: le impostazioni vecchie restano valide (il modello unico
è quello dei file, il VAD si accende); il filtro VAD si scarica con il primo modello Whisper,
e se manca si trascrive senza; la scelta per la traduzione accetta solo modelli che
traducono, e senza una scelta si usa il primo scaricato che traduce (nell'ordine del
catalogo, quindi il più preciso).

## Rimandato

Voxtral come allegato audio, Canary e Parakeet con sherpa-onnx, riconoscimento di chi
parla.
