# 0031 — Trascrizione di file audio con whisper.cpp

**Stato:** accettata (28-11-2026), realizzata il 29-11-2026. Durante la realizzazione
l'interfaccia è diventata una **pagina a parte, Trascrizione**, come Modelli (vedi
"Nell'interfaccia"), e sono cambiati due dettagli tecnici: i pezzi WAV restano in memoria
invece che su disco, e il server è protetto da un segreto nell'indirizzo (vedi "Esito delle
verifiche"). Catalogo, un modello per uso, Parakeet e VAD sono estesi
dall'[ADR 0034](0034-modelli-e-usi-della-trascrizione.md).

## Contesto

Oggi gli allegati ([CH-5](../requisiti.md)) sono testo, PDF e immagini: un file audio
viene rifiutato perché "non è un file di testo". L'utente ha registrazioni m4a e mp3 da
trascrivere e oggi può farlo solo facendo eseguire a un agente whisper.cpp installato a
mano, con una conferma per ogni comando e il limite di 10 minuti per comando
([ADR 0008](0008-agenti-e-terminale.md)).

I requisiti escludono la **generazione** di audio, non il suo ascolto: trascrivere è audio
in ingresso e resta nel perimetro. La trascrizione è anche la base per la voce in chat
(microfono → testo), che avrà un suo ADR.

Su whisper.cpp (verificato il 28-11-2026 sulla pagina delle release e sul README del
server):

- le release con i binari sono quelle numerate (`b5907`, 20-11-2026); le `v1.9.x` hanno
  solo i sorgenti. Per Windows x64 ci sono `whisper-bin-win-cuda-12.4.0-x64.zip`
  (736 MB, librerie CUDA comprese), `whisper-blas-bin-x64.zip` (22 MB) e
  `whisper-bin-x64.zip` (9 MB), tutte con impronta SHA-256. **Non c'è una build Vulkan
  per Windows x64**;
- `whisper-server` risponde su `POST /inference` (multipart: `file`, `response_format`,
  `temperature`, `prompt`…), cambia modello con `POST /load`, ha `--language auto`,
  `--translate`, `--vad` (con un modello VAD a parte) e ascolta su `127.0.0.1` di base;
- legge **solo WAV**. `--convert` converte gli altri formati ma vuole ffmpeg, e il README
  stesso avverte di usarlo solo in un ambiente isolato.

## Decisione

### Il motore

- Nuovo modulo `whisper` (realizzato accanto ad `audio` per la decodifica e a
  `transcription` per impostazioni e coda), costruito come la gestione di llama.cpp
  ([ADR 0002](0002-motore-locale-llama-server.md), [ADR 0014](0014-modelli-locali-varianti-visione-download.md)):
  build fissata nel codice (`WHISPER_CPP_BUILD = "b5907"`), archivi con dimensione e
  impronta scritte nel codice e controllate prima dell'estrazione, installazione in
  `bin/whisper.cpp/b5907-<variante>`.
- Varianti: **CUDA** (GPU NVIDIA) e **CPU** (`blas`). Chi ha una GPU AMD o Intel usa la
  CPU finché non esiste una build Vulkan per Windows.
- `whisper-server` si avvia **solo quando serve** (una trascrizione) su una porta libera
  di `127.0.0.1`, senza `--convert`, e si chiude dopo 5 minuti senza uso, come il motore
  degli embedding ([ADR 0017](0017-rag-locale.md)). Ha il suo registro
  (`whisper-server.log`) nella diagnostica.
- **Memoria:** sulla GPU il modello Whisper è un processo in più accanto ai modelli di
  chat, quindi passa dallo stesso controllo dell'[ADR 0029](0029-piu-modelli-locali.md)
  (stima contro VRAM libera, con il margine). Se non entra, l'errore lo dice e offre di
  trascrivere **sulla CPU** (più lento) o di scaricare un modello di chat; niente si
  scarica da solo. Non viola la collocazione unica dell'[ADR 0003](0003-collocazione-memoria.md):
  quella riguarda un modello e la sua cache KV, e il modello Whisper sta tutto in una
  sola memoria.

### I modelli

- I modelli Whisper **non sono GGUF** (sono file `ggml-*.bin`): non entrano nella
  libreria dei modelli di chat. Hanno una sezione a parte nella pagina Trascrizione, con un
  elenco breve scritto nel codice (nome, dimensione, impronta, indirizzo su Hugging
  Face), scaricati con il meccanismo dell'[ADR 0006](0006-download-modelli.md) (file
  `.part`, ripresa, impronta) in `models/whisper/`.
- Proposto di base: **large-v3-turbo** (buon compromesso tra velocità e qualità, anche
  in italiano), con in alternativa una versione quantizzata più piccola e **large-v3**
  per la qualità massima. Le dimensioni e le impronte si prendono dalla pagina dei
  modelli quando si scrive l'elenco; questo ADR non le dà per buone.
- Si può aggiungere un modello già scaricato scegliendo il file.

### Decodifica dell'audio nel nucleo

- I formati si leggono in Rust con **symphonia** (MP3, AAC/M4A, FLAC, OGG/Vorbis, WAV),
  si portano a **16 kHz mono** e si mandano al server come WAV. Niente ffmpeg: nessun
  programma in più da scaricare e nessuna conversione affidata a un processo esterno.
- Un file che symphonia non sa leggere (per esempio un m4a con un codec diverso da AAC)
  dà un errore chiaro con il nome del formato.
- **File lunghi:** l'audio si divide in pezzi di circa 10 minuti, tagliati dove c'è
  silenzio se possibile, e si trascrive un pezzo alla volta. Così si mostra
  l'avanzamento ("pezzo 3 di 12"), si può interrompere tra un pezzo e l'altro, e una
  richiesta non resta aperta per un'ora. Il testo di un pezzo va come `prompt` al
  successivo, per non perdere il filo. Il server tiene il modello caricato tra un pezzo e
  l'altro.

### Nell'interfaccia

- **In chat:** un file audio allegato (con la graffetta o trascinato) mostra la sua barra
  di avanzamento sotto la casella e si trascrive **subito**, non all'invio: dura minuti.
  Finché non ha finito, "Invia" aspetta; si può togliere l'allegato e la trascrizione si
  ferma. Il risultato diventa un **allegato di testo** ("intervista.m4a (trascrizione)"),
  quindi va con qualsiasi modello, locale o cloud. Nel messaggio salvato resta il testo,
  non l'audio.
- **Trascrivi senza chattare:** nella pagina **Trascrizione** (nella barra laterale, dopo
  Modelli) si scelgono uno o più file, che vanno in coda e si trascrivono uno alla volta;
  il risultato si salva in `.txt`, oppure in `.srt` con i tempi, o si copia. È la strada
  per chi deve solo trascrivere, senza passare da una conversazione.
- **Una pagina sola per tutto** (deciso il 29-11-2026, al posto di Modelli → Trascrizione
  e Strumenti → Trascrizione): la stessa pagina tiene i lavori, i modelli Whisper (catalogo,
  download, file aggiunti a mano), le opzioni (lingua, traduzione, GPU o processore) e il
  motore whisper.cpp (varianti installate, installazione). Così chi trascrive trova tutto
  in un posto, e la pagina Modelli resta dei modelli di chat.
- **Lingua:** di base "riconosci da sola", con la possibilità di fissarla (più
  affidabile su file corti o con rumore) e di tradurre in inglese. I modelli **turbo non
  traducono** (il README di OpenAI: "not trained for translation tasks", restituiscono la
  lingua originale). Con l'[ADR 0034](0034-modelli-e-usi-della-trascrizione.md) la
  traduzione usa un suo modello, scelto tra quelli che traducono (aggiunto il 29-11-2026).
- Il limite di 150.000 caratteri per allegato vale anche qui (circa 2-3 ore di parlato).
  Oltre, l'allegato si taglia come oggi e l'interfaccia lo dice; il file salvato da
  "Trascrivi" invece è sempre intero.

### Dati e permessi

- L'audio non lascia il PC (GE-3). I pezzi WAV vanno al server dalla memoria: nessun file
  temporaneo sul disco, nemmeno se la trascrizione si interrompe.
- Allegare un file non richiede cartelle concesse, come per gli altri allegati: è
  l'utente a sceglierlo.
- Per ora **nessuno strumento per gli agenti** e nessun endpoint nell'API locale:
  arriveranno se servono, con la classe di rischio "lettura" per uno strumento che
  trascrive un file in una cartella concessa.
- Nuovo requisito **CH-10**: trascrizione di file audio in locale.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| ffmpeg per convertire (`--convert` o un ffmpeg scaricato dall'app) | Un programma grande in più da scaricare e aggiornare, e una conversione di file arbitrari affidata a un processo esterno, che il README di whisper.cpp stesso sconsiglia fuori da un ambiente isolato |
| whisper.cpp dentro il nucleo come libreria (`whisper-rs`) | Andrebbe compilato con CUDA insieme all'app, che diventerebbe molto più grande anche per chi non trascrive; un processo a parte si scarica solo se serve e, se si blocca, non porta giù il nucleo |
| `whisper-cli` lanciato per ogni file invece del server | Ricaricherebbe il modello a ogni pezzo; il server lo tiene caricato |
| Dare l'audio direttamente a un modello di chat che lo capisce (Voxtral, Qwen2.5-Omni con llama.cpp) | Dipende dal modello caricato, non è verificato con la build b12110, e per una trascrizione fedele Whisper è più affidabile. Si può aggiungere più avanti come allegato "audio" per quei modelli |
| Trascrizione con un servizio cloud (API Whisper di OpenAI e simili) | Manderebbe registrazioni personali fuori dal PC e costerebbe a ogni minuto; si potrà offrire come scelta esplicita, non di base |
| Trascrivere al momento dell'invio, come i PDF | Un file di un'ora bloccherebbe l'invio per minuti senza avanzamento |

## Conseguenze

- Un secondo motore da tenere aggiornato, con le sue impronte, come llama.cpp. La build
  CUDA di whisper.cpp usa CUDA 12.4 e porta le sue librerie (736 MB), separate da quelle
  di llama.cpp (CUDA 13.4).
- Una dipendenza nuova nel nucleo (symphonia e un ricampionatore); va controllata la
  licenza (symphonia è MPL-2.0) e quanto pesa nell'eseguibile.
- Con un modello di chat da 7B caricato, il modello Whisper di base dovrebbe entrare
  accanto su 12 GB di VRAM; su schede più piccole spesso si trascrive sulla CPU.
- La diagnostica e il backup includono le impostazioni della trascrizione, non i modelli
  (si riscaricano).

## Esito delle verifiche (29-11-2026)

Provate con la build CPU (`whisper-blas-bin-x64.zip`) e il modello `base-q5_1`, su un
WAV sintetizzato in italiano, uno stereo a 44,1 kHz, un MP3 di 5 min 16 s e un WAV di
25 minuti; la build CUDA e i modelli grandi restano da provare sui file dell'utente.

1. `whisper-server` di `b5907` parte su Windows in circa un secondo e trascrive. Gli
   archivi ufficiali mettono tutto in `Release/` (anche quello CUDA, di cui si è letto
   l'elenco dei file senza scaricarlo).
2. Velocità sulla CPU (i5-14400F, 8 thread, `base-q5_1`): l'MP3 da 5 min 16 s in 36 s, il
   WAV da 25 minuti (3 pezzi) in 73 s. La qualità dei modelli grandi e la GPU sono da
   provare sui file veri.
3. `response_format` accetta `json`, `verbose_json` (con i segmenti e i loro tempi),
   `text`, `srt` e `vtt`. L'app chiede `verbose_json` e scrive da sé `.txt` e `.srt`,
   sommando i tempi dei pezzi. Il testo è UTF-8 corretto. Ciò che non è WAV dà `400`.
4. symphonia 0.6.1 legge l'MP3 (anche con i tag ID3) e i WAV; gli m4a dell'utente sono
   da provare.

Scoperto durante la verifica: `whisper-server` **non ha una chiave d'accesso** e risponde
con `Access-Control-Allow-Origin: *`, quindi qualunque programma o pagina web del PC
potrebbe usarlo. L'app lo avvia con `--request-path /<segreto casuale>`: tutti gli
indirizzi (anche `/load` e `/health`) rispondono `404` senza il segreto (provato).

Scoperto rileggendo il codice il 30-11-2026: `whisper-server` stampa sulla sua uscita normale
ogni segmento trascritto (`[00:00:00.000 --> …]  testo`), e l'app la scriveva in
`whisper-server.log`, le cui ultime 40 righe vanno nella diagnostica. Ora l'uscita normale
si butta e nel registro resta solo l'uscita degli errori (avvio, caricamento, errori); i
registri vecchi si ripuliscono all'avvio e la diagnostica salta comunque quelle righe.

Altri dettagli della realizzazione: il file si legge a pezzi in un thread a parte mentre
il server lavora sul precedente (in memoria ci sono al più il pezzo che si legge, quello
pronto e il WAV che si trascrive, circa 100 MB, anche per file di ore); i pezzi WAV vanno al server dalla memoria, senza file temporanei; un pezzo
di solo silenzio non si manda (Whisper sul silenzio inventa frasi); fermare un lavoro
spegne il server, che altrimenti finirebbe il pezzo occupando GPU o processore; le
trascrizioni vanno una alla volta, in ordine.

## Da verificare per primo, quando si realizza (come era scritto)

1. Che `whisper-server` di `b5907` (CUDA e CPU) parta su Windows e trascriva un WAV.
2. Velocità e qualità in italiano di large-v3-turbo e di large-v3 sui file dell'utente,
   sulla GPU e sulla CPU (i5-14400F).
3. Quali `response_format` accetta davvero il server (il README mostra solo `json`; per
   `.srt` servono i tempi dei segmenti).
4. Che symphonia legga gli m4a dell'utente (AAC) e gli mp3.

## Rimandato

Voce in chat (microfono e lettura delle risposte), strumento di trascrizione per gli
agenti, endpoint nell'API locale, riconoscimento di chi parla, build Vulkan quando
whisper.cpp la pubblicherà per Windows.
