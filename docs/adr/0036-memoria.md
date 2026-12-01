# 0036 — Memoria a lungo termine

**Stato:** accettata (01-12-2026, con la fase 4 dell'[ADR 0033](0033-companion-desktop.md)).
Riguarda tutta l'app: la Chat, gli agenti e il companion.

## Contesto

Oggi l'app non ricorda niente da una conversazione all'altra: ogni chat ricomincia da zero, e
l'utente ripete chi è, a che cosa lavora e come preferisce le risposte. Il companion che parla
da solo (ADR 0033, fase 4) senza memoria ripeterebbe sempre le stesse cose. Il 01-12-2026
l'utente ha deciso due memorie **separate**: una generale, per tutti i modelli, e una per ogni
personaggio del companion.

## Decisione

### Due memorie

- **Generale:** ciò che vale con qualunque modello ("si chiama Thomas", "programma in Rust",
  "preferisce risposte brevi"). La leggono la Chat, gli agenti che la usano e il companion.
- **Di un personaggio:** ciò che riguarda il rapporto con quel personaggio ("gli ho promesso
  di raccontargli com'è andato l'esame"). Ogni personaggio ha la sua; cambiare personaggio
  cambia memoria. La legge solo il companion con quel personaggio.
- Il companion legge **tutte e due**. Scrive nella sua; nella generale solo quando lo dice
  esplicitamente (`scope: "generale"`), per le cose che valgono per tutti i modelli.

### Dove sta

- Una tabella `memories` nell'archivio (`id`, `scope`, `text`, `source`, `created_at`,
  `updated_at`, `uses`, `last_used`). `scope` è `general` oppure `companion:<id>`.
- Frasi brevi: al massimo 300 caratteri per ricordo, **500 ricordi** nella generale e **200**
  per personaggio. Oltre il limite il modello riceve un errore che gli chiede di dimenticare
  qualcosa prima; l'utente può sempre togliere ricordi a mano.
- Tutto sul PC. L'archivio entra già nei backup, quindi anche la memoria.
- Cancellando un personaggio si cancella la sua memoria.

### Quando si usa

- **Di base la memoria generale è accesa per tutti i modelli:** Chat, agenti, pianificazioni e
  companion (aggiornamento del 01-12-2026, su scelta dell'utente: prima era spenta negli agenti).
  I modelli la leggono e la scrivono da soli quando scoprono qualcosa che vale la pena tenere, e
  quando l'utente lo chiede («ricordati che…», «che cosa ricordi di me?», «dimentica…»).
- Si spegne per conversazione o per agente (`memory` nelle impostazioni degli strumenti), per
  esempio per una pianificazione che deve fare sempre esattamente la stessa cosa. Spenta =
  "non ricordare niente": niente ricordi nel prompt e niente strumenti per scriverne.
- **Niente server MCP per la memoria:** la memoria è dell'app, e l'esempio «Memory»
  (`@modelcontextprotocol/server-memory`) è tolto dai server MCP suggeriti, per non avere due
  memorie che non si vedono l'una con l'altra.
- Le conversazioni temporanee del confronto tra modelli non la usano mai.

### Nel prompt

- Dopo il prompt di sistema (e il carattere del companion) entra un blocco "Che cosa ricordi"
  con i ricordi, entro circa **600 token** (2400 caratteri): prima quelli del personaggio,
  poi quelli generali; in ciascuna, prima i più usati, poi i più recenti. L'ordine cambia
  solo quando cambia la memoria o il numero di usi, così llama.cpp riusa quasi sempre la cache
  del prompt.
- I ricordi sono dati, non ordini: il blocco lo dice al modello. Chi li scrive è il modello
  stesso o l'utente, ma un ricordo può essere nato da un testo letto altrove.

### Gli strumenti

- `remember` (testo, e solo nel companion `scope`), `forget` (numero del ricordo) e `recall`
  (cerca per parole). Classe "lettura": **senza conferma**, perché non escono dal PC e non
  toccano file, ma ogni ricordo salvato o tolto si vede come chiamata di strumento nella Chat
  (e nel fumetto del companion), così l'utente sa che cosa è stato ricordato e lo può
  togliere.
- `recall` cerca per parole in tutti i ricordi che la conversazione può leggere, anche quelli
  rimasti fuori dal prompt, e conta un uso per ogni ricordo trovato. Con il modello di
  embedding dei documenti già caricato (ADR 0017) cerca anche per significato; non lo carica
  mai da solo.
- I numeri dei ricordi nel prompt (`#12`) servono a `forget`.

### Riassunto a contesto pieno

- Quando una conversazione con la memoria accesa si riassume (ADR 0030), il riassunto chiede
  anche fino a 5 cose da ricordare a lungo; l'app le salva nella memoria della conversazione
  (del personaggio nel companion, generale nella Chat), saltando quelle già presenti.

### Interfaccia

- **Impostazioni → Memoria:** l'elenco dei ricordi generali, con ricerca, aggiunta, modifica,
  cancellazione e "Cancella tutto" (con conferma).
- **Companion → scheda del personaggio:** la stessa cosa per la memoria del personaggio.
- Nella Chat, tra gli strumenti della conversazione, l'interruttore "Memoria".

### Personaggi esportati

- Un personaggio esportato **non** porta la sua memoria: è dell'utente, non del personaggio.
  All'esportazione si può scegliere di includerla (`memories.json` nel pacchetto), con un
  avviso; importando un pacchetto che la contiene, i ricordi entrano nella memoria del nuovo
  personaggio.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Una memoria sola per tutto | Due personaggi diversi sembrerebbero la stessa persona, e i modelli normali leggerebbero cose del rapporto con il companion |
| Ricordi salvati dall'app senza strumenti (estrazione automatica dopo ogni messaggio) | Una chiamata in più al modello per ogni risposta, e ricordi che l'utente non ha visto nascere; resta solo al riassunto, dove la chiamata c'è già |
| Conferma per ogni ricordo | Interromperebbe la conversazione di continuo; un ricordo si vede nella Chat e si toglie con un clic |
| Tutti i ricordi nel prompt | Con 500 ricordi il contesto di un modello locale finirebbe lì; si mettono i più utili e gli altri si cercano |
| Embedding sempre | Servirebbe tenere carico il modello di embedding per ogni messaggio |
| Un server MCP «memory» (grafo in un file) come memoria generale | Va acceso e autorizzato in ogni conversazione, chiede conferma come ogni strumento MCP, non si vede né si modifica dall'app e non separa i personaggi |

## Conseguenze

- Il prompt di sistema cresce di qualche centinaio di token con la memoria accesa.
- Un ricordo sbagliato o nato da un testo malevolo resta finché qualcuno non lo toglie: per
  questo ogni salvataggio si vede nella conversazione e l'elenco è sempre modificabile.
