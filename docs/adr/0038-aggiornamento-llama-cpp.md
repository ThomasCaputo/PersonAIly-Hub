# 0038 — Aggiornamento di llama.cpp dall'app

**Stato:** accettata e realizzata (02-12-2026). Lettura da GitHub, download, impronte ed
estrazione della v1.1.0 (b12774, CUDA 13.5) provati in una cartella di prova, e la b12774 ha
caricato Gemma 4 12B sulla RTX 3060; il pulsante dell'interfaccia non è ancora stato provato
nell'app.

## Contesto

L'app installa una build **fissa** di llama.cpp (`LLAMA_CPP_BUILD`, oggi b12110), con le
impronte SHA-256 degli archivi scritte nel codice (ADR 0002, 0014). È la build con cui gli
argomenti di `llama-server` sono stati provati. Ma llama.cpp esce più volte al giorno, e i
modelli nuovi (architetture nuove, teste MTP dell'ADR 0037) arrivano solo con le build nuove:
oggi per averle bisogna aspettare una versione dell'app.

## Decisione

### Controllo

- Si seguono le **versioni stabili**, non le build di ogni giorno. Dal 2026 llama.cpp pubblica
  versioni stabili (`v0.9.0`, che è la b12110 dell'app; `v1.1.0` del 26-11-2026) che non hanno
  archivi: hanno solo `nightly-tag.txt`, con il nome della build a cui corrispondono (v1.1.0 →
  b12774). Le build `bNNNNN`, che escono più volte al giorno, sono marcate come pre-release.
- L'app chiede a GitHub l'ultima versione stabile
  (`api.github.com/repos/ggml-org/llama.cpp/releases/latest`), ne legge `nightly-tag.txt`
  (controllato con la sua impronta, come gli archivi) e poi la release di quella build
  (`releases/tags/<build>`), dove stanno gli archivi. Tre richieste piccole, nessun dato
  dell'utente. Verificato il 02-12-2026: v1.1.0 → b12774, con CUDA 13.5, Vulkan e CPU.
- **Quando:** aprendo la sezione Motore (pagina Modelli), se l'utente lascia acceso il controllo
  degli aggiornamenti (Impostazioni → Aggiornamenti, `check_updates`, lo stesso interruttore
  dell'aggiornamento dell'app, ADR 0020); e sempre con il pulsante **Controlla aggiornamenti**.
  Il risultato si tiene in memoria per 6 ore: aprire e chiudere la pagina non ripete le
  richieste. Un errore di rete mostra solo un avviso discreto.
- Si confronta con la build più recente **installata della variante in uso** (CUDA, Vulkan o
  solo processore). Le build si confrontano per numero (`b12110` < `b12345`), non per ordine
  alfabetico (prima `b9999` sarebbe risultata più recente di `b12110`).

### Che cosa si scarica

- **CUDA:** l'archivio `llama-<build>-bin-win-cuda-<versione>-x64.zip` e le librerie
  `cudart-llama-bin-win-cuda-<versione>-x64.zip` della stessa versione di CUDA. Si resta sulla
  **stessa versione principale di CUDA** della build fissa (13), scegliendo la più recente: una
  versione principale nuova può chiedere un driver NVIDIA più recente, e quella si avrà con
  una versione dell'app.
- **Vulkan** e **solo processore:** l'archivio della variante.
- Se nella release manca un archivio della variante (succede per qualche minuto, mentre GitHub
  finisce di caricarli), l'aggiornamento non si propone.

### Integrità

- Per le build nuove le impronte non possono stare nel codice: si usano quelle che GitHub
  calcola per ogni file della release (il campo `digest`, `sha256:…`). Senza impronta il file
  **non si scarica**. Dimensione e impronta si controllano come per la build fissa, prima di
  estrarre.
- I file si scaricano solo da `github.com/ggml-org/llama.cpp/releases/download/<build>/`,
  con l'indirizzo costruito dall'app; nome della build e nomi dei file devono avere la forma
  attesa.
- La fiducia è minore della build fissa (si crede a GitHub e all'account `ggml-org`, non a
  un'impronta controllata da noi): l'interfaccia lo dice ("build più recente, non ancora
  provata con l'app") e l'aggiornamento parte solo da un clic dell'utente.

### Installazione e ritorno indietro

- La build nuova si installa **accanto** a quella di prima (`b12345-cuda` accanto a
  `b12110-cuda`), nello stesso modo dell'installazione normale: cartella temporanea, poi
  rinomina. I modelli già caricati continuano con la loro; dal prossimo caricamento si usa la
  build più recente della variante scelta.
- La build di prima **resta**: se la nuova non carica un modello (un'opzione cambiata, un
  errore), con "Elimina" sulla nuova si torna a quella di prima. L'utente cancella la vecchia
  quando vuole.
- Un'installazione alla volta, come oggi.

### Interfaccia

Nella sezione Motore:

- "È disponibile llama.cpp v1.1.0 (b12774) (in uso: b12110), pubblicata il …" con
  **Aggiorna** e la dimensione del download, oppure "llama.cpp è aggiornato";
- **Controlla aggiornamenti**, sempre disponibile;
- la stessa barra di avanzamento dell'installazione.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Solo la build fissa, aggiornata con le versioni dell'app | Modelli nuovi e correzioni arrivano solo quando esce una versione dell'app |
| Aggiornare da solo, senza chiedere | Una build non provata può rompere il caricamento: deve essere una scelta dell'utente |
| Sostituire la build di prima | Senza un ritorno indietro un aggiornamento sbagliato lascerebbe l'utente senza motore |
| Un elenco firmato dal progetto con le build provate | Servirebbe pubblicarlo a ogni build provata; si può aggiungere dopo, con la stessa interfaccia |
| Proporre l'ultima build di ogni giorno | Escono più volte al giorno e GitHub le segna come pre-release: l'avviso ci sarebbe sempre, per build mai consolidate |
| Controllo a ogni avvio dell'app | Una richiesta in più per chi non apre mai la pagina Modelli; basta quando la si apre |

## Conseguenze

- Una build nuova può non capire un argomento che l'app passa a `llama-server`: l'errore resta
  quello del caricamento, e si torna indietro eliminando la build nuova.
- L'API di GitHub senza autenticazione accetta 60 richieste all'ora per indirizzo: con il
  controllo tenuto 6 ore non si arriva mai al limite.
- Con la v1.1.0 la variante CUDA passa da CUDA 13.4 a 13.5 (stessa versione principale): sulla
  RTX 3060 dell'utente, con il driver installato, funziona (02-12-2026).
