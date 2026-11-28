# 0030 — Contesto oltre il nativo con YaRN, e che cosa fare a contesto pieno

**Stato:** accettata e realizzata (28-11-2026). Provata con `app-server` su una RTX 3060:
Gemma 3 1B (nativo 32768) caricato a 65536 con YaRN ×2 (llama.cpp conferma
`freq_scale = 0.5` e "custom YaRN scaling detected") e a 70000 rifiutato; con contesto 2048,
nove turni da circa 220 token: "dimentica" toglie quattro turni al nono e riparte dal 63% del
contesto, "riassumi" con Qwen2.5 7B scrive un riassunto con nome e colore preferito
dell'utente e il modello li ritrova quando glieli si chiede, "fermati" dà l'errore con i
token. L'interfaccia è provata solo dai test automatici.

## Contesto

Ogni modello è addestrato su un contesto massimo (`{arch}.context_length` nel GGUF). Le
posizioni dei token sono codificate con RoPE: oltre quella lunghezza il modello vede
rotazioni mai incontrate e degrada. llama.cpp **non** estende il contesto da solo: con
`--ctx-size` oltre il nativo avvisa ("possible training context overflow") e basta, a meno
che il GGUF non dichiari già una scalatura (`rope.scaling.type`), scelta da chi ha
preparato il modello.

Con un modello locale il contesto è quello scelto al caricamento (8-32 mila token), e una
chat lunga lo riempie. Fino alla 1.4.2 l'utente riceveva l'errore grezzo di llama-server
(`request (3010 tokens) exceeds the available context size`), senza rimedio.

## Decisione

### YaRN al caricamento

- Il GGUF dice se il modello si può estendere (`ContextExtension`): **available** se ha
  RoPE senza scalature, **builtIn** se ne ha già una (`rope.scaling.type` yarn o linear, o
  il tensore `rope_freqs.weight` di Llama 3.1): applicarne un'altra sopra lo rovinerebbe;
  **unavailable** senza contesto nativo o dati di RoPE.
- `LoadParams::extend_context` (spento di base) permette un contesto fino a **2×** il
  nativo (`YARN_MAX_FACTOR`). Oltre il doppio, senza riaddestramento, la perdita di
  precisione è troppa; il nucleo rifiuta un contesto più grande.
- Solo se il contesto scelto supera il nativo si passano a llama-server
  `--rope-scaling yarn --rope-scale <contesto/nativo> --yarn-orig-ctx <nativo>`: il fattore
  è il minimo necessario. YaRN, a differenza della scalatura lineare, lascia intatte le
  frequenze delle distanze brevi e corregge la temperatura dell'attenzione (llama.cpp la
  ricava dal fattore).
- La stima della memoria non cambia formula: la cache KV cresce già col contesto.

### Contesto pieno, scelto per conversazione

`ToolSettings::context_policy` (con le altre impostazioni della chat, predefinita nelle
Impostazioni), solo per i modelli locali:

- **dropOldest** (predefinita): il modello smette di leggere i turni più vecchi.
- **summarize**: i turni più vecchi diventano un riassunto scritto dal modello stesso, che
  va nel prompt di sistema; un riassunto successivo integra il precedente.
- **stop**: errore chiaro, nulla si perde senza saperlo. Gli agenti usano sempre questo:
  dimenticando l'inizio perderebbero il compito.

Come funziona:

- Prima di ogni invio la richiesta si misura **con llama-server stesso**
  (`/apply-template` e poi `/tokenize`): template, strumenti e prompt di sistema compresi.
  Le immagini si stimano a 768 token l'una. Se la misura non riesce, la richiesta parte lo
  stesso e un eventuale errore di llama-server diventa un messaggio leggibile.
- Si tiene libero lo spazio della risposta: i "token massimi" del preset, altrimenti un
  ottavo del contesto, tra 256 token e metà contesto.
- Si taglia solo all'inizio di un turno (un messaggio dell'utente), così chiamate e
  risultati degli strumenti restano insieme, e mai l'ultimo turno.
- Dopo un taglio la conversazione occupa al massimo il **65%** dello spazio: il taglio
  successivo arriva molti messaggi dopo, e nel frattempo il prefisso del prompt non cambia,
  così llama.cpp riusa la cache invece di rileggere tutto.
- Il punto di taglio (id del primo messaggio letto) e il riassunto sono salvati nella
  conversazione (schema 14). Valgono solo se quel messaggio è nel ramo che si vede: per la
  struttura ad albero, i messaggi prima di lui sono allora proprio quelli riassunti.
- Durante il ciclo con gli strumenti, se i risultati riempiono il contesto, i turni vecchi
  si tolgono solo per quella risposta (o, con "fermati", si dà errore).

## Conseguenze

- Il riassunto costa una generazione in più (qualche secondo), e un modello piccolo
  riassume male: Gemma 3 1B ha scritto un riassunto giusto ma poi non l'ha usato.
- Misurare costa due richieste locali a ogni invio, di pochi millisecondi.
- Non si applica ai modelli cloud: hanno contesti enormi e lo segnalano da sé.
- La stima di 768 token per immagine può sbagliare per modelli che ne usano molti di più.
