# 0037 — File di supporto dei modelli: visione, MTP, modelli bozza, LoRA

**Stato:** accettata e realizzata (02-12-2026). MTP provato con Gemma 4 12B sulla RTX 3060, con
la b12110 e con la b12774 (v1.1.0, [ADR 0038](0038-aggiornamento-llama-cpp.md)); modello bozza e
LoRA solo con test automatici.

## Contesto

Accanto a un modello, nelle cartelle scaricate da Hugging Face, ci sono spesso file `.gguf`
che **non sono modelli da usare da soli** ma lo aiutano:

- il **componente visivo** (`mmproj`, architettura `clip`): fa leggere le immagini. L'app lo
  usa già (ADR 0014), ma lo riconosce solo dal nome del file;
- la **testa MTP** (previsione di più token, per esempio `mtp-gemma-4-12B-it.gguf`, architettura
  `gemma4-assistant`): propone qualche token in anticipo e il modello li controlla tutti
  insieme, quindi genera più in fretta con lo stesso risultato;
- un **modello bozza** (un modello piccolo della stessa famiglia, per esempio Qwen2.5 0.5B per
  Qwen2.5 7B): fa lo stesso lavoro della testa MTP, ma è un modello completo;
- un **adattatore LoRA** (`general.type = adapter`): cambia lo stile o le capacità del modello
  senza toccarne i pesi.

Fino al 02-12-2026 l'app mostrava i primi due come modelli a sé ("12B Assistant", un secondo
"Firefly v5"), che non funzionavano. La correzione di quel giorno li nasconde, ma l'app ancora
non li usa.

## Decisione

### Riconoscere i file dai metadati, non dal nome

- Ogni `.gguf` trovato nelle cartelle si classifica leggendo l'intestazione (che l'app legge già):
  `clip` → visione; architettura che finisce con `-assistant`, o con lo stesso schema delle
  teste MTP che llama.cpp riconosce → MTP; `general.type = adapter` → LoRA; `general.type =
  imatrix` → ignorato (serve solo a chi quantizza). Il nome resta un aiuto per scegliere tra più
  candidati, come oggi per `mmproj`.
- Un file di supporto si **abbina** a un modello della **stessa cartella** e della stessa
  famiglia: per la visione e la testa MTP, stessa architettura di base (`gemma4-assistant` →
  `gemma4`) e stessa larghezza (`embedding_length_out` della testa = `embedding_length` del
  modello); per LoRA, `adapter.lora.alpha` e l'architettura dichiarata nel file. Con più
  candidati vince il nome più simile.
- I file di supporto **non compaiono** nell'elenco dei modelli. Nella scheda del modello si vede
  che cosa ha accanto ("legge le immagini", "MTP", "2 LoRA"). Quelli che non si abbinano a nessun
  modello si elencano in fondo alla pagina Modelli, sotto "File di supporto senza modello", con
  la loro dimensione: così l'utente sa che cosa occupa il disco e li può cancellare.

### Usarli al caricamento

Nella scheda del modello, sotto i parametri di caricamento, una sezione **Accelerazione e
aggiunte**:

- **Previsione di più token (MTP):** compare solo se c'è una testa MTP abbinata. **Accesa di
  base.** L'app passa la testa a `llama-server` con l'opzione che la build in uso prevede.
- **Modello bozza:** un menu con i modelli locali compatibili (stessa architettura di base e
  stesso vocabolario: stesso numero di token e stesso `tokenizer.ggml.model`). Spento di base,
  perché tiene in memoria un secondo modello. Si passa con `--model-draft`. Se c'è la testa MTP
  il modello bozza non si propone: fanno la stessa cosa.
- **LoRA:** l'elenco degli adattatori abbinati, ognuno con un interruttore e una forza
  (`--lora-scaled`). Spenti di base.
- Il componente visivo resta com'è ("Ingresso immagini").

### Memoria

- La stima della memoria (ADR 0003) somma i pesi dei file di supporto accesi, nella stessa
  memoria del modello. La cache KV della testa MTP si calcola con le stesse regole del modello
  (`shared_kv_layers`: la testa di Gemma 4 12B riusa tutta la cache del modello, quindi non ne
  aggiunge). Il modello bozza ha la sua cache KV, con lo stesso contesto.
- Se con un'aggiunta accesa il modello non entra più, la stima lo dice e indica l'aggiunta da
  spegnere.

### Download

- Scaricando un modello da Hugging Face (ADR 0006/0014) l'app propone anche i file di supporto
  dello stesso repository, come fa già con il componente visivo: la testa MTP si scarica di
  base insieme al modello, se esiste; i LoRA si propongono ma non si scelgono da soli.

### Verificato all'inizio della realizzazione (02-12-2026)

1. **Opzioni:** già la b12110 carica `gemma4-assistant`, con `--spec-type draft-mtp
   --spec-draft-model <testa>`; il modello bozza con `--spec-type draft-simple`. Nella stessa
   memoria del modello: `--spec-draft-ngl all`, oppure `--spec-draft-device none
   --spec-draft-ngl 0` in RAM; la cache della bozza con lo stesso tipo (`--spec-draft-type-k/v`).
   La forza dei LoRA non passa da `--lora-scaled`, che vuole `FILE:FORZA` e si confonde con i
   due punti di `C:\`: si caricano con `--lora` (separati da virgole, quindi un percorso con una
   virgola si rifiuta) e la forza si imposta subito dopo l'avvio con `POST /lora-adapters`.
2. **Velocità**, Gemma 4 12B Q4_K_M, contesto 8192, 300-400 token a temperatura 0: senza MTP
   37,5 token/s, con MTP **63-71 token/s** sulla b12110 e **66-76 token/s** sulla b12774, con
   circa il 70% dei token proposti accettati. La VRAM cresce di 0,3 GB (la stima conta il file
   intero, 0,4 GB). MTP resta **acceso di base**.
3. **Ragionamento e strumenti** con MTP acceso: la chiamata allo strumento esce uguale
   (`finish_reason: tool_calls`, argomenti corretti) e il ragionamento c'è.

Nella cartella dell'utente la classificazione dai metadati abbina a Gemma 4 12B il suo componente
visivo e la testa MTP, a Firefly v5 il componente visivo `….mmproj-Q8_0.gguf` che prima
risultava un modello a sé, e propone Firefly v5 e Nemotron E4B come bozze di Gemma 4 12B (stesso
vocabolario).

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Riconoscere i file solo dal nome (come oggi per `mmproj`) | Ogni autore li chiama a modo suo: `mmproj-…`, `….mmproj-Q8_0`, `mtp-…`. Bastava un punto per sbagliare |
| Mostrarli nell'elenco come modelli, con un'etichetta | Si potrebbero caricare da soli, e non funzionano |
| MTP sempre spenta, da accendere a mano | È velocità gratuita con lo stesso risultato: chi non sa che cosa sia non la accenderebbe mai |
| Modello bozza scelto dall'app | Due modelli in memoria non sono gratuiti; meglio una scelta esplicita |
| LoRA cambiati a caldo (`/lora-adapters` di `llama-server`) | Utile, ma è un'altra funzione; per ora si sceglie al caricamento |

## Conseguenze

- Leggere l'intestazione di ogni file per classificarlo rende un po' più lenta la scansione
  delle cartelle (lo fa già per i modelli; i file di supporto sono pochi e piccoli).
- Le opzioni di `llama-server` per MTP e bozza cambiano tra le build: stanno in `local/mod.rs`
  con le altre (ADR 0002), e una build troppo vecchia per MTP nasconde l'interruttore.
