# 0033 — Companion sul desktop

**Stato:** accettata (28-11-2026), aggiornata il 30-11-2026 (personaggi importabili,
scorciatoia, fasi: vedi in fondo). Fasi 1 e 2 realizzate il 30-11-2026; fasi 3-5 da fare dopo la prova dell'utente. Dipende dalla voce
([ADR 0032](0032-voce-in-chat.md)) e, per vedere lo schermo, da un modello con visione
([ADR 0014](0014-modelli-locali-varianti-visione-download.md)). Le cose da verificare sono
il primo passo della realizzazione (vedi in fondo).

## Contesto

L'utente vuole un personaggio che vive sul desktop, come le app di "desktop mate" che si
trovano su Steam: si muove sullo schermo, parla e ascolta, vede quello che c'è a video e
usa gli strumenti dell'app. Il "cervello" è PersonAIly Hub, con un modello locale o cloud.
Le app di terze parti di solito non permettono di collegare un modello esterno, quindi il
companion è dell'app.

## Decisione

### La finestra del personaggio

- Una seconda finestra di Tauri, `companion`: **trasparente, senza bordi, sempre in primo
  piano, fuori dalla barra delle applicazioni**. I clic passano alle finestre sotto, tranne
  sul personaggio e sul suo fumetto: la finestra accende e spegne il passaggio dei clic
  seguendo il mouse.
- Si apre e si chiude dal menu dell'area di notifica e dall'app, anche con la finestra
  principale chiusa ([ADR 0013](0013-nucleo-in-area-di-notifica.md)). Si può avviare con
  Windows insieme al nucleo.
- La finestra si esclude dalle catture dello schermo, così il personaggio non vede sé
  stesso.

### L'aspetto: due tipi di avatar

- **3D VRM:** file `.vrm` (formato aperto; si creano gratis con VRoid Studio), disegnati con
  three.js e three-vrm. Espressioni, sguardo che segue il mouse, respiro, bocca che segue
  la voce.
- **2D a immagini:** una cartella con un file `companion.json` che dice quale immagine
  (PNG, GIF o WebP animati) usare per ogni stato: fermo, parla, ascolta, pensa, felice,
  triste, sorpreso, dorme, "non guardo". Per la bocca bastano due immagini (chiusa e
  aperta) alternate seguendo la voce.
- L'utente sceglie quale usare e **solo quello si carica in memoria**: three.js si scarica
  nella finestra solo con un avatar VRM.
- Nell'app c'è un avatar 2D semplice di base, fatto per l'app. Gli altri li porta
  l'utente. Di un VRM si mostrano le condizioni d'uso scritte dall'autore nel file.
- **Stati ed emozioni:** il modello può aggiungere alla risposta un'emozione (`[felice]`);
  l'app la toglie dal testo e la passa all'avatar. Gli stati di lavoro (ascolta, pensa,
  parla, usa uno strumento) li decide l'app, non il modello.

### Movimento

- Si trascina dove si vuole e resta lì al riavvio. Da solo cammina lungo il bordo basso
  dello schermo (sopra la barra delle applicazioni), si siede, si annoia, si addormenta se
  il PC è inattivo e si sveglia quando l'utente torna.
- Con più schermi resta su quello dove l'utente l'ha messo.
- Il fumetto mostra il testo della risposta (anche senza voce) e i pulsanti utili: rispondi,
  ferma, non guardare.

### Il cervello: un agente con una conversazione sua

- Il companion è un **agente** ([ADR 0008](0008-agenti-e-terminale.md)) con un profilo
  suo: modello (locale o cloud), carattere (il prompt di sistema), strumenti e permessi.
  Si configura in una sezione Companion dell'app.
- Ha **una conversazione sola che continua nel tempo**. A contesto pieno vale "riassumi"
  dell'[ADR 0030](0030-contesto-pieno-e-yarn.md), così ricorda le cose importanti senza
  crescere all'infinito. La conversazione si vede anche nell'app, come le altre.
- Gli si parla scrivendo nel fumetto o a voce (premi e parla, ADR 0032). La risposta si
  legge ad alta voce se la voce è accesa per il companion.

### Vedere lo schermo

- **Su richiesta:** pulsante nel fumetto, scorciatoia, oppure chiedendoglielo ("guarda
  qui"): il modello ha uno strumento `look_at_screen`, in classe "lettura".
- **A intervalli:** ogni N minuti (impostazione, **spenta di base**) l'app cattura lo
  schermo e lo passa al modello, che decide se dire qualcosa.
- Cattura nel nucleo (con una libreria come xcap): lo schermo dove sta il companion o la
  finestra attiva, a scelta, ridotta a circa 1280 pixel di lato per spendere meno token.
- **Le catture vecchie escono dal contesto:** nella conversazione restano solo le **ultime
  2** immagini (impostazione); le precedenti diventano una riga di testo ("schermata delle
  14:32, tolta") e resta solo ciò che il modello ne aveva detto. Si fa in `context.rs`, che
  già riconosce le immagini nei messaggi. Le catture non si salvano su disco.
- **Senza visione:** se il modello del companion non vede le immagini, si può scegliere un
  secondo modello "occhi" (locale, accanto all'altro, [ADR 0029](0029-piu-modelli-locali.md))
  che descrive lo schermo a parole per il primo.
- **Cloud:** di base lo schermo lo vedono **solo modelli locali**. Mandarlo a un modello
  cloud è una scelta esplicita, con un avviso la prima volta, perché la schermata esce dal
  PC.

### Smettere di guardare

- **"Non guardare"** per un tempo scelto (15 minuti, 1 ora, finché non lo dico io): dal
  fumetto, dal menu dell'area di notifica, con una scorciatoia o chiedendolo ("smetti di
  guardare finché non te lo ridico"). In quest'ultimo caso il modello chiama lo strumento
  `pause_screen`, che non chiede conferma perché toglie una capacità invece di darla.
- **La pausa la fa rispettare l'app, non il modello:** finché dura, il nucleo non cattura
  niente, né a intervalli né su richiesta. `look_at_screen` risponde "lo schermo è in
  pausa" e l'avatar lo mostra (occhi chiusi o un'icona).
- **Riprendere è dell'utente:** con il pulsante, la scorciatoia o il menu; se lo chiede a
  parole, il modello può chiamare `resume_screen`, ma l'app mostra una conferma. Così un
  testo letto su una pagina web non può far ripartire la vista.
- **App in cui non guarda mai:** un elenco di programmi (per nome del processo) e di parole
  nel titolo della finestra (per esempio il nome della banca). Se una di queste è in primo
  piano, o anche solo visibile sullo schermo catturato, la cattura non si fa.

### Iniziativa

- Il companion può **parlare da solo**: saluti quando torni, promemoria che gli hai chiesto,
  commenti su ciò che vede a intervalli. Frequenza regolabile (mai, raramente, normale,
  spesso) e orari di silenzio.
- **Non disturbare:** con un'app a schermo intero in primo piano (giochi, presentazioni,
  video) tace e non cattura; si può accendere anche a mano per un tempo scelto.
- L'iniziativa **non carica mai un modello da sola**: se il modello locale del companion
  non è caricato, aspetta che l'utente gli parli. Con un modello cloud vale il limite di
  spesa, e ogni intervento conta.
- I **promemoria** sono uno strumento del companion (`remind_me` con data e ora) che usa lo
  stesso orologio delle pianificazioni ([ADR 0028](0028-agenti-pianificati.md)).

### Strumenti e permessi

- Gli stessi degli agenti: file nelle cartelle concesse, web, terminale, documenti, skill,
  server MCP e plugin installati, con le **conferme di sempre**. Niente di nuovo da
  imparare sui permessi.
- **Mouse e tastiera non ci sono per ora**, ma l'idea resta aperta: arriveranno come una
  nuova classe di strumenti, "controllo del PC", con conferma per ogni azione e un ADR loro.
  Gli strumenti si aggiungono come oggi, quindi non serve preparare niente adesso.

### Requisiti

Nuova sezione dei requisiti, **CO** (companion), con CO-1 finestra e avatar, CO-2
conversazione e voce, CO-3 vista dello schermo con pausa ed esclusioni, CO-4 iniziativa.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Collegarsi a un'app di companion di Steam | Di solito non permettono di usare un modello esterno; sarebbe legarsi a un programma di altri |
| Live2D per il 2D | È l'aspetto 2D migliore, ma l'SDK Cubism ha una licenza proprietaria con condizioni per chi lo distribuisce; si può riconsiderare dopo averla letta |
| Finestra disegnata in nativo invece che con WebView2 | Molta meno RAM, ma tutto il disegno (VRM compreso) andrebbe rifatto a mano |
| Catture continue ogni pochi secondi | Troppa VRAM o troppa spesa, e troppo invadente; gli intervalli in minuti, spenti di base, bastano per commentare |
| Lasciare la pausa della vista al modello ("ok, non guardo") | Un modello può sbagliare o essere ingannato da un testo sullo schermo; la pausa deve essere dell'app |
| Tenere tutte le catture nel contesto | Riempirebbero il contesto in pochi minuti; restano le ultime e il resto diventa testo |
| Un tipo di sessione nuovo per il companion | Un agente con una conversazione continua fa già tutto, con permessi e registro che l'utente conosce |

## Conseguenze

- La finestra del companion è una seconda WebView2: con il companion aperto la RAM dell'app
  sale di qualche centinaio di MB anche con la finestra principale chiusa (GE-4 vale a
  companion chiuso). L'avatar VRM pesa più di quello 2D.
- Per vedere lo schermo in locale serve un modello con visione caricato: con 12 GB di VRAM
  stanno un 7B con visione oppure un modello di chat più un piccolo modello "occhi".
- Le esclusioni per app e titolo riducono il rischio ma non lo annullano: la pausa manuale
  resta la difesa principale, e la guida lo dice.

## Da verificare per primo, quando si realizza

1. Finestra trasparente con passaggio dei clic che si accende e spegne seguendo il mouse in
   Tauri 2 su Windows, senza scatti.
2. Esclusione della finestra del companion dalle catture.
3. RAM della seconda WebView2 con un avatar VRM e con uno 2D.
4. Riconoscere l'app a schermo intero e le finestre visibili per le esclusioni.
5. Licenza dell'SDK Cubism, se si vuole riconsiderare Live2D.

## Aggiornamento del 30-11-2026: personaggi importabili e piano di realizzazione

Ripreso dopo le ADR 0032 e 0035 (voce e corsia della voce). Decisioni dell'utente:

### Il companion è personalizzabile al 100%

- Chiunque usi l'app deve poter farsi il **suo** personaggio, anche uno preso da fuori (un
  VRM di un personaggio famoso, per esempio). L'app importa file e non controlla di chi sia
  il personaggio: le condizioni d'uso scritte nel VRM si mostrano, il resto è dell'utente.
- Un personaggio è un **pacchetto**: una cartella (o un `.zip` da importare) con
  `companion.json` e i suoi file. Dentro: nome, carattere (prompt di sistema), avatar 2D a
  immagini **oppure** VRM, emozioni che il modello può usare, e la **voce**.
- **La voce del personaggio:** una delle voci dell'app (WinRT o Piper, ADR 0032) con la sua
  velocità, **oppure un modello Piper incluso nel pacchetto** (nel formato di sherpa-onnx:
  `.onnx` con `tokens.txt`, vedi l'esito della fase 2), letto dalla stessa sherpa-onnx
  delle voci Piper. Così chi trova o addestra
  una voce Piper per il suo personaggio la mette nel pacchetto. Le voci clonate da un
  campione restano rimandate (ADR 0032): servono altri modelli e un'ADR loro.
- Ogni campo si cambia anche dall'app, nella sezione Companion, senza toccare il JSON; il
  pacchetto si può esportare per condividerlo.
- **Personaggio di base:** una creaturina "pino ghiacciato" nei colori della grafica
  dell'app, disegnata in SVG per tutti gli stati. È un pacchetto come gli altri, solo
  incluso nell'app.
- **Sicurezza dell'importazione:** un pacchetto è solo dati. Niente script, niente HTML; lo
  `.zip` si estrae controllando ogni percorso (niente `..` né percorsi assoluti) e con un
  limite di dimensione; il JSON si valida; le immagini si mostrano come immagini. Il
  carattere importato si mostra prima di usarlo, perché è un prompt scritto da altri.

### Scorciatoia per parlargli

- Impostabile. Con il companion acceso si sceglie se usa **una scorciatoia sua** (di base
  F10) **oppure F9** come la chat. Con F9 condiviso, F9 parla al companion **solo quando la
  finestra principale non è in primo piano**; con la finestra principale davanti resta alla
  chat. La dettatura passa dalla corsia della voce (ADR 0035), quindi non aspetta i file.

### Fasi

1. **Finestra e avatar 2D:** finestra trasparente con passaggio dei clic, trascinamento,
   posizione ricordata, menu dell'area di notifica, esclusione dalle catture, camminata sul
   bordo basso, sonno a PC inattivo; formato del pacchetto, importazione ed esportazione,
   personaggio di base. Qui i punti 1, 2 e 3 (2D) di "Da verificare".
2. **Cervello e voce:** profilo agente del companion, conversazione continua con
   "riassumi", fumetto, premi e parla con la scorciatoia, lettura con la voce del
   personaggio (anche Piper del pacchetto) e bocca che segue la voce, emozioni tolte dal
   testo, sezione Companion nell'app.
   **Qui ci si ferma** perché l'utente lo provi dal vivo (anche la voce dell'ADR 0032/0035,
   che nell'app non è ancora provata).
3. **Vista dello schermo:** cattura nel nucleo, `look_at_screen`, `pause_screen`,
   `resume_screen` con conferma, esclusioni per app e titolo, ultime 2 catture nel
   contesto, modello "occhi", avviso per il cloud.
4. **Iniziativa e promemoria:** intervalli, frequenza, orari di silenzio, non disturbare a
   schermo intero, saluto al ritorno, `remind_me` sull'orologio delle pianificazioni.
5. **Avatar VRM:** three.js e three-vrm in un pezzo caricato solo con un VRM (incluso
   nell'app, niente download), espressioni, sguardo, respiro, bocca; misura della RAM.

### Versione

Prima esce la **1.5.0** con trascrizione e voce (ADR 0031, 0032, 0034, 0035), quando
l'utente le ha provate; il companion arriva nella **1.6.0**.

## Esito della fase 1 (30-11-2026)

1. **Finestra e passaggio dei clic (punto 1 di "Da verificare").** Tauri 2.12 ha tutto:
   finestra trasparente senza bordi né ombra, sempre in primo piano, fuori dalla barra delle
   applicazioni, aperta senza prendere il fuoco. Il passaggio dei clic lo decide il guscio:
   ogni 40 ms confronta il mouse con il rettangolo dell'immagine disegnata, che la finestra
   gli manda, e chiama `set_ignore_cursor_events` solo quando cambia. Niente scatti visti.
2. **Esclusione dalle catture (punto 2).** `content_protected` di Tauri usa
   `WDA_EXCLUDEFROMCAPTURE`: in una cattura dello schermo fatta con `CopyFromScreen` il
   personaggio non c'è.
3. **Movimento.** La finestra è alta quanto il personaggio più lo spazio del fumetto (fase
   2), larga almeno 320 pixel. Cammina solo se poggia sul bordo basso dell'area di lavoro
   (tolleranza 48 pixel): trascinato altrove resta lì; lasciato vicino al bordo si appoggia e
   riprende. Uno spostamento non chiesto dal cammino conta come trascinamento. La posizione si
   salva con il nome dello schermo dopo 0,7 s di fermo; se lo schermo non c'è più torna in
   basso a destra su quello principale. Dorme dopo i minuti scelti di PC inattivo
   (`GetLastInputInfo`) e si sveglia contento.
4. **Pacchetti.** `companion.json` di formato 1 come descritto sopra; un VRM per ora si
   rifiuta con un messaggio chiaro (fase 5). Limiti: 200 file e 300 MB per pacchetto, 20 MB
   per immagine; collegamenti e percorsi che escono dalla cartella rifiutati. Le immagini
   passano alla finestra come indirizzi `data:` (la CSP resta quella di prima); l'elenco
   carica solo l'immagine "fermo". I personaggi entrano nei backup (`companions/`).
5. **Carattere da leggere.** Si ricorda l'impronta SHA-256 del carattere visto: un
   personaggio importato (o sostituito) chiede conferma, mostrando il carattere, prima di
   essere usato; quello scritto o modificato nell'app conta come visto.
6. **RAM (punto 3):** non misurata ancora; da guardare nell'app installata, con Pino.
7. Chiudere la finestra principale con il companion aperto, se l'app non deve restare
   nell'area di notifica, chiude tutto come prima.

## Esito della fase 2 (30-11-2026)

1. **Una conversazione della chat, non una sessione di agente.** Il "cervello" è una
   conversazione normale, creata la prima volta e ricordata nelle impostazioni del
   companion: ha già tutto quello che l'ADR chiedeva all'agente (modello, prompt di sistema,
   strumenti con le conferme e il registro, "riassumi" a contesto pieno, che si accende da
   solo) e si vede nella Chat. Una sessione di agente è pensata per un compito con un
   inizio e una fine e non riassume. Il modello e il carattere sono quelli scelti nella
   pagina Companion; gli strumenti si scelgono aprendo la conversazione nella Chat.
2. **Prompt di sistema:** il carattere (solo se l'utente l'ha visto), più due righe su
   come rispondere nel fumetto e sui segni delle emozioni, nella lingua dell'interfaccia
   (`[felice]`, `[triste]`, `[sorpreso]` e le emozioni in più). La finestra toglie il segno
   da fumetto e lettura; nella Chat resta visibile.
3. **Premi e parla con una scorciatoia globale** (`tauri-plugin-global-shortcut`). Con la
   scorciatoia della chat, il companion la registra solo mentre la finestra principale non
   ha il fuoco (altrimenti la toglierebbe alla chat). Il microfono è quello della
   dettatura (ADR 0032/0035): provato dal vivo, Parakeet in memoria si carica in 6,7 s e
   trascrive una frase in 0,2 s. Windows ripete il messaggio della scorciatoia finché il
   tasto è giù: le ripetizioni e una pressione entro 0,5 s dal rilascio si ignorano.
4. **La voce del personaggio:** una voce dell'app oppure una voce Piper/VITS nel formato
   di sherpa-onnx dentro il pacchetto (`model`, `tokens`, `espeakData` facoltativa). Il
   formato cambia rispetto alla fase 1 (`config` → `tokens`): una voce Piper "grezza" non ha
   i metadati che sherpa-onnx esige, e senza quelli la libreria chiude il programma invece
   di dare un errore; per questo prima di caricarla si cerca `sample_rate` nel file.
5. **La bocca:** il thread che parla manda ogni 50 ms il volume dell'audio in coda
   (`VoiceEvent::Output`); sopra una soglia la finestra mostra "bocca aperta", sotto "bocca
   chiusa" (o "parla", se il personaggio non le ha). Provato: 86 eventi in una risposta.
6. **Conferme nel fumetto:** "Consenti" (una volta) o "Rifiuta". "Sempre" resta nella Chat.

## Rimandato

Voci clonate da un campione, mouse e tastiera, il personaggio che si siede sulle finestre o interagisce con loro,
memoria a lungo termine oltre il riassunto, più companion insieme, conversazione a mani
libere (ADR 0032), Live2D.
