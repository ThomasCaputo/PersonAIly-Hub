# 0033 — Companion sul desktop

**Stato:** accettata (28-11-2026), aggiornata il 30-11-2026 (personaggi importabili,
scorciatoia, fasi: vedi in fondo). Fasi 1 e 2 realizzate il 30-11-2026, fase 3 il 30-11-2026,
fase 5 (VRM) il 01-12-2026, anticipata su scelta dell'utente; fase 4 (ampliata) il
01-12-2026, con la memoria dell'[ADR 0036](0036-memoria.md). Dipende dalla voce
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

## Esito della fase 3 (30-11-2026)

1. **Cattura nel nucleo con le API di Windows**, non con xcap: `StretchBlt` dallo schermo
   (con `HALFTONE`) riduce già a 1280 pixel di lato e la crate `png`, già nel progetto
   tramite Tauri, codifica: niente dipendenze nuove. Su Linux per ora lo strumento risponde
   che non sa guardare.
   **Che cosa si cattura** (scelta dell'utente del 01-12-2026, al posto di "schermo o
   finestra in primo piano"): quando guarda da solo (`look_at_screen`) sempre **tutto lo
   schermo** dove sta il companion; quando glielo chiedi tu («Guarda» nel fumetto o nei
   menu) una finestra trasparente copre quello schermo e scegli la zona trascinando un
   rettangolo (un clic o Invio: tutto lo schermo; Esc, tasto destro o passare a un'altra
   finestra: annulla). La copertura è esclusa dalle catture, e prima di aprirla si
   controlla che il companion possa guardare (pausa, modello), così l'errore arriva subito.
2. **Esclusioni:** prima di catturare si elencano le finestre visibili, non ridotte a icona
   e non nascoste dal sistema (`DWMWA_CLOAKED`) che toccano la zona; se una è di un
   programma escluso (nome del processo, con o senza `.exe`) o ha nel titolo una parola
   esclusa, la cattura non si fa e il motivo non ripete il titolo. Di base sono esclusi
   KeePass, KeePassXC, 1Password e Bitwarden.
3. **Le catture non vanno su disco:** nella conversazione si salva solo il testo
   `[Schermata delle 14:32]` (un messaggio dell'utente subito dopo i risultati degli
   strumenti, perché i messaggi `tool` non portano immagini né in llama.cpp né nello
   standard OpenAI); l'immagine resta in memoria e si rimette nel messaggio a ogni invio.
   Restano le ultime N (2 di base, da 1 a 5); le altre, e tutte dopo un riavvio, diventano
   `[Schermata delle 14:32, tolta dal contesto]`. Gli indirizzi web in questi messaggi non
   contano come scritti dall'utente (protezione dalla fuga di dati, ADR 0007).
4. **Strumenti** solo nella conversazione del companion: `look_at_screen` e `pause_screen`
   in classe "lettura"; `resume_screen` chiede **sempre** conferma, e "Consenti sempre" vale
   una volta sola. Con un modello senza strumenti nel template (Gemma 3) resta il pulsante
   «Guarda» del fumetto, che cattura e poi manda il messaggio.
5. **Pausa** salvata nelle impostazioni (sopravvive al riavvio), con l'ora di fine o
   "finché non lo dico"; le impostazioni mandate dall'interfaccia non la cambiano. Nel
   fumetto, nel menu del personaggio e nell'area di notifica (con il companion aperto); a
   vista ferma il personaggio mostra lo stato "non guardo". Una scorciatoia apposta non c'è:
   bastano fumetto e menu.
6. **Modello "occhi":** se il modello del companion non vede le immagini, la cattura va al
   modello "occhi" scelto (già caricato: non si carica da solo), che la descrive; al
   companion arriva solo il testo. Con un modello cloud (del companion o "occhi") serve il
   permesso esplicito nella pagina Companion, chiesto con un avviso. La spesa della
   descrizione con un "occhi" cloud rispetta il limite ma non si conta nel costo dei
   messaggi.
7. **Da provare dal vivo:** cattura con un modello con visione (per esempio Gemma 3 4B con
   mmproj), esclusioni con un programma vero, finestra in primo piano su più schermi.

## Esito della fase 5 (01-12-2026)

Anticipata prima della fase 4 su scelta dell'utente: l'obiettivo è la qualità dei companion
3D migliori in commercio, e l'aspetto è la differenza più grande.

1. **Importare un VRM:** «Importa un modello VRM» accetta un `.vrm` da solo (0.x o 1.0, fino
   a 250 MB) e ne fa un pacchetto (`model.vrm`, nome e autore presi dal modello, carattere
   vuoto). Anche un pacchetto (cartella o zip) può avere `"avatar": {"type": "vrm", "file":
   …, "emotions": {…}}`: il formato resta il **formato 1**, perché il tipo `vrm` c'era già.
   Il nucleo (`crates/core/src/vrm.rs`) legge solo l'intestazione GLB e il JSON, senza
   dipendenze nuove: versione, titolo, autori, condizioni d'uso, nomi delle espressioni (quelli
   di VRM 0.x tradotti come fa three-vrm: `joy` → `happy`) e la miniatura, letta dal pezzo
   binario solo per l'anteprima. Il modello intero si legge all'importazione e quando si
   sostituisce; dopo basta che il file ci sia.
2. **Condizioni d'uso:** quelle scritte nel modello si mostrano nella scheda, tradotte quando
   le chiavi e i valori sono quelli del formato; l'app non le fa rispettare.
3. **Il disegno** è nella finestra del companion, con three.js e three-vrm (MIT) in un pezzo
   caricato con `import()` solo da un personaggio VRM. Il modello passa come dati binari
   (`tauri::ipc::Response`, un `ArrayBuffer`), non come JSON né come file servito. La CSP
   aggiunge `blob:` a `img-src` e `connect-src`: il caricatore glTF di three.js legge le
   texture dentro il modello da indirizzi `blob:` creati nella pagina stessa.
4. **Animazione procedurale, niente file di animazione:** per ogni stato una posa delle ossa
   normalizzate (`vrmPose.ts`, provato), e sopra a ogni fotogramma respiro, ondeggiare,
   battito delle palpebre, passi, penzolare, saltelli, sguardo verso il mouse (testa per il
   70% dell'angolo, occhi con il `lookAt` del modello), bocca sulle vocali `aa`/`oh`/`ee`/
   `ih`/`ou` a caso con l'apertura dal volume della voce (`VoiceEvent::Output`); senza voce,
   mentre risponde, la bocca si muove da sola. Le rotazioni di VRM 0.x si specchiano su x e
   z (come negli esempi di three-vrm). Il mouse lo dà il guscio (`companion_cursor`, ogni
   100 ms, fermo mentre dorme).
5. **Fisica di capelli e vestiti:** quella del modello (`springBone` di three-vrm). Personaggio
   e camera si spostano nel mondo insieme alla finestra, così a schermo restano fermi ma la
   fisica sente il cammino e il trascinamento; uno spostamento oltre 160 pixel in un colpo
   (rimesso a terra, un altro schermo) non dà scossoni.
6. **Finestra:** lo spazio del personaggio VRM è alto 1,6 volte la larghezza (una figura in
   piedi), quindi la finestra è più alta (478 pixel logici a grandezza 1 invece di 370); si
   ridimensiona verso l'alto quando cambia il personaggio. Disegno a 30 fotogrammi al secondo
   (15 mentre dorme). La zona cliccabile è il rettangolo delle ossa proiettate più un
   margine, aggiornato ogni 200 ms.
7. **Se il modello non si disegna** (file rovinato, WebGL assente) il fumetto dice perché e
   la finestra mostra Pino.
8. **Emozioni:** felice, triste e sorpreso usano l'espressione con lo stesso nome; se manca,
   una vicina (felice → `relaxed`, sorpreso → bocca `oh`). Nel pacchetto `emotions` lega
   un'emozione (anche una delle tre) a un'espressione qualsiasi del modello; quelle in più
   entrano nel prompt come per i personaggi a immagini.
9. **Provato** con il modello di esempio di three-vrm (`VRM1_Constraint_Twist_Sample.vrm`,
   VRM 1.0, 10,8 MB): importazione, condizioni d'uso e miniatura nella pagina, passaggio del
   modello come `ArrayBuffer` (239 ms), disegno nella finestra vera del companion con la CSP
   dell'app, e tutte le pose una per una. Da quella prova: seduto con le ginocchia su (con le
   gambe distese i piedi uscivano verso chi guarda), piedi nella zona cliccabile, discesa del
   bacino più lenta e passo della fisica limitato a 1/24 s (con fotogrammi lenti capelli e
   vestiti "esplodevano"), e una tela nuova a ogni montaggio (React in sviluppo monta due
   volte, e il WebGL chiuso di una tela non torna).
10. **Da provare dal vivo:** un modello VRM 0.x, la RAM e la GPU con un VRM (punto 3 di "Da
    verificare"), il movimento a 30 fotogrammi al secondo (la prova sopra li faceva avanzare
    a mano).

## Fase 4 ampliata (accettata il 01-12-2026)

La fase 4 era "iniziativa e promemoria". Dopo il confronto con i companion migliori in
commercio si allarga: un companion che parla da solo è utile solo se sa **di che cosa**
parlare (memoria, contesto, agenda), se sa **quando tacere** e se ha un carattere ben
descritto. L'utente ha accettato tutto il 01-12-2026, con due richieste: la memoria del
companion è separata da quella dei modelli normali (ma lui le legge tutte e due), ed è di
ogni personaggio; e il carattere si descrive con una scheda completa. I punti con ★ sono
quelli della fase 4 originale.

### A. Quando parla da solo

1. ★ **Frequenza:** mai, raramente, normale, spesso (di base: raramente). È una probabilità
   per occasione, non un timer fisso, così non sembra un orologio. Un **tetto al giorno** di
   interventi spontanei (di base 20) vale comunque.
2. ★ **Orari di silenzio** (di base 23:00–8:00) e ★ **non disturbare**: con un'app a schermo
   intero in primo piano (giochi, video, presentazioni, anche le videochiamate riconosciute
   dallo stato di Windows "presentazione/occupato") tace, non cattura e non legge ad alta voce;
   si accende anche a mano per 30 minuti, 1 ora, 2 ore, dal fumetto, dal menu e dall'area di
   notifica.
3. ★ **Mai un modello caricato da solo:** se il modello locale non è caricato, l'iniziativa
   aspetta; con un modello cloud vale il limite di spesa e ogni intervento conta.
4. **"Meno spesso" e "Non ora"** sotto ogni intervento spontaneo: il primo abbassa la frequenza
   di un gradino, il secondo zittisce per un'ora. Così si regola senza aprire la pagina.
5. Un intervento spontaneo **non prende il fuoco** e il fumetto si chiude da solo; nella Chat
   è segnato come "di sua iniziativa".

### B. Di che cosa parla (le occasioni)

Ogni occasione si accende o si spegne da sola nella pagina Companion.

1. ★ **Saluto al ritorno:** quando ti svegli il PC dopo una pausa lunga, un saluto adatto
   all'ora (con un VRM, un cenno della mano: nuovo stato "saluta").
2. ★ **Promemoria:** strumento `remind_me` (data e ora, o "tra 20 minuti") sull'orologio
   delle pianificazioni (ADR 0028). Il promemoria arriva anche **con il companion nascosto**,
   come notifica di Windows; un elenco nella pagina li mostra e li cancella.
3. ★ **Commenti sullo schermo a intervalli** (ogni N minuti, **spento di base**): con le
   stesse regole della fase 3 (pausa, esclusioni, solo modelli locali salvo permesso), e il
   modello può rispondere "niente da dire" senza che compaia nulla.
4. **Pause dal PC:** dopo un tempo scelto di uso continuo (di base spento; 60 o 90 minuti)
   ti propone di alzarti. Calcolo dell'app (`GetLastInputInfo`), non del modello.
5. **Agenda e agenti:** avvisa prima di una pianificazione (ADR 0028) e annuncia i risultati
   degli agenti pianificati ("il riassunto delle notizie è pronto"), con un pulsante per
   aprirlo nell'app.
6. **Contesto leggero senza guardare:** ora del giorno, da quanto sei al PC e, solo se lo
   permetti, il **nome del programma** in primo piano (non il titolo, non lo schermo), con le
   stesse esclusioni della vista. Basta per "stai programmando da due ore".

### C. Memoria a lungo termine: due memorie separate

Senza memoria l'iniziativa ripete sempre le stesse cose. I companion migliori ricordano nome,
progetti e preferenze. Oggi l'app non ha nessuna memoria a lungo termine: ne nascono **due,
separate**.

1. **Memoria generale** (nuova, per tutta l'app): ciò che vale per qualunque modello, per
   esempio "si chiama Thomas", "programma in Rust", "preferisce risposte brevi". La usano la
   Chat e gli agenti; si accende o si spegne per conversazione (di base accesa nella Chat,
   spenta negli agenti e nelle pianificazioni, che devono restare ripetibili). Si vede e si
   modifica in Impostazioni → Memoria.
2. **Memoria di ogni personaggio:** ciò che riguarda il rapporto con quel personaggio ("gli
   ho promesso di raccontargli com'è andato l'esame", "le piace quando la chiamo Neve").
   Ogni personaggio ha la sua, così chi ha più personaggi li ha diversi l'uno dall'altro;
   cambiare personaggio cambia memoria. Si vede e si modifica nella pagina Companion, nella
   scheda del personaggio.
3. **Chi legge che cosa:** i modelli normali leggono **solo** la memoria generale. Il
   companion legge **tutte e due**: la sua e quella generale. Scrive nella sua; nella
   generale solo con lo strumento apposito (`remember` con `scope: "generale"`), per le cose
   che valgono per tutti i modelli, e la Chat mostra da dove arriva ogni ricordo.
4. **Strumenti:** `remember`, `forget` e `recall`, in classe "lettura" (senza conferma, ma
   ogni ricordo salvato o tolto si vede nel fumetto e nella Chat). Frasi brevi; al massimo
   500 ricordi nella memoria generale e 200 per personaggio.
5. **Nel prompt:** i ricordi più recenti e più usati, entro un limite di token, dopo il
   carattere (prima quelli del personaggio, poi quelli generali); gli altri si cercano con
   `recall` (per parole, e per significato con gli embedding dei documenti,
   [ADR 0017](0017-rag-locale.md), se il modello di embedding è caricato).
6. **Tutto sul PC, tutto modificabile:** leggere, correggere, cancellare, cancellare tutto,
   anche "non ricordare niente" per una conversazione. Entrano nei backup. Un personaggio
   esportato **non** porta la sua memoria (è tua, non del personaggio), salvo una scelta
   esplicita all'esportazione, con un avviso.
7. Il riassunto a contesto pieno ([ADR 0030](0030-contesto-pieno-e-yarn.md)) propone al
   modello di salvare come ricordi le cose importanti prima di dimenticare la conversazione
   vecchia.
8. La memoria generale merita un'ADR sua (riguarda tutta l'app): si scrive all'inizio della
   fase 4, con le decisioni qui sopra.

### E. La scheda del personaggio

Oggi il carattere è un unico testo libero. Diventa una **scheda**, con campi tutti
facoltativi che l'app trasforma nel prompt di sistema (il testo libero resta, per chi lo
preferisce o per aggiungere altro):

1. **Chi è:** nome, età apparente, che cos'è (persona, creatura, robot…), aspetto in due
   righe (serve al modello per parlare di sé), storia o provenienza.
2. **Carattere:** temperamento (per esempio allegro, calmo, sarcastico, timido, tsundere),
   tre o quattro tratti, cose che ama e che non sopporta, paure e manie.
3. **Come parla:** registro (formale, amichevole, scherzoso), lunghezza delle risposte,
   modi di dire ed esclamazioni tipiche, uso di emoji, lingua (anche "rispondi sempre in
   giapponese" con il fumetto tradotto, come la modalità anime dei companion in commercio,
   se il modello la regge), **esempi di battute** (due o tre scambi di prova, il modo più
   efficace per fissare uno stile).
4. **Il rapporto con te:** che ruolo ha (amico, assistente, mentore, compagno di giochi,
   fratello o sorella…), come ti chiama, quanto è affettuoso o distaccato.
5. **Limiti suoi:** argomenti che evita, cose che non fa mai (si aggiungono alle regole
   dell'app, non le sostituiscono).
6. **Iniziativa propria:** quanto è chiacchierone (sposta la frequenza di A.1 di un gradino
   in su o in giù) e di che cosa gli piace parlare da solo.
7. **Anteprima e prova:** la pagina mostra il prompt che ne esce e un pulsante «Prova» che
   fa una domanda di esempio al modello scelto, senza toccare la sua conversazione.
8. **Aiuto a scriverla:** «Riempi da una descrizione» chiede al modello di compilare la
   scheda da due righe ("una ragazza volpe un po' dispettosa che ama i videogiochi"); il
   risultato si rilegge prima di salvarlo.
9. La scheda sta in `companion.json` (`"profile": {…}`, facoltativo: il formato resta 1, chi
   non la ha usa `personality` come oggi) e viaggia con il personaggio esportato. Una scheda
   importata va letta prima di usarla, come oggi il carattere (si confronta l'impronta del
   prompt che ne esce).

### F. Piccoli miglioramenti da fare insieme

1. **Modalità fantasma:** una scorciatoia (di base nessuna) che rende il personaggio
   trasparente ai clic e un po' più trasparente a vista, per lavorare sotto di lui.
2. **Grandezza libera** (cursore da 0,5 a 2) al posto delle quattro grandezze fisse, utile
   soprattutto con i VRM.
3. **VRM:** gesti per le occasioni (saluta, annuisce, si stiracchia quando si annoia) e un
   tocco sulla testa che lo fa reagire; più espressioni miste (felice e sorpreso insieme).
4. **Misure:** RAM e GPU del companion con Pino e con un VRM (punto 3 di "Da verificare"),
   nella guida.

### Fuori dalla fase 4

Restano rimandati: voci clonate da un campione, Live2D (licenza Cubism da leggere),
conversazione a mani libere, mouse e tastiera, più companion insieme.

## Rimandato

Voci clonate da un campione, mouse e tastiera, il personaggio che si siede sulle finestre o interagisce con loro,
più companion insieme, conversazione a mani
libere (ADR 0032), Live2D.

## Esito della fase 4 (01-12-2026)

1. **Memoria:** realizzata come dice l'[ADR 0036](0036-memoria.md) (tabella `memories`,
   strumenti `remember`/`forget`/`recall`, blocco nel prompt, Impostazioni → Memoria, memoria
   del personaggio nella pagina Companion, `memories.json` solo se scelto all'esportazione).
2. **L'orologio dell'iniziativa sta nel guscio** (ogni 20 secondi, anche a companion nascosto,
   per i promemoria) e chiama `Core::companion_tick` con i secondi di PC inattivo; la scelta
   (`decide`, provata) è nel nucleo. Le probabilità per occasione: chiacchiera ogni 15 minuti
   con 15/35/60%, saluto con 50/85/100% (raramente/normale/spesso); il resto (pianificazioni,
   pause, schermo) non tira a sorte. Fra due interventi spontanei almeno 8 minuti. Saluto dopo
   20 minuti di PC inattivo; "presente" = meno di 2 minuti di inattività; la pausa dal PC si
   azzera con 5 minuti di inattività. Il conto giornaliero sta in memoria: un riavvio lo
   azzera.
3. **Non disturbare:** `SHQueryUserNotificationState` (occupato, Direct3D a schermo intero,
   presentazione) più quello acceso a mano (`quiet_until`, salvato). "Non ora" = `muted_until`
   un'ora; "Meno spesso" abbassa la frequenza di un gradino.
4. **L'intervento** è un messaggio dell'utente che inizia con «[Di sua iniziativa · …]» con
   l'occasione e il contesto leggero (ora, giorno, minuti al PC, programma se permesso); il
   modello può rispondere solo `[silenzio]`, e allora i messaggi nati da quell'intervento si
   cancellano. La finestra apre il fumetto solo quando c'è testo da mostrare, senza fuoco. Il
   messaggio non conta come scritto dall'utente per la protezione dalla fuga di dati.
5. **Promemoria:** tabella `reminders`, strumento `remind_me` in classe "lettura" (solo nella
   conversazione del companion) con `in_minutes` o `at` (ora locale, oggi o domani, oppure
   data e ora). All'ora giusta: il companion lo dice se è aperto e non in "non disturbare"
   (senza modello mostra il testo così com'è); altrimenti una notifica di Windows.
6. **Pianificazioni:** avviso 5 minuti prima; i risultati arrivano dall'evento delle
   pianificazioni e si annunciano entro 30 minuti.
7. **Scheda del personaggio:** `profile` in `companion.json` (formato 1),
   `crates/core/src/companion_profile.rs`; l'impronta del carattere visto copre anche la scheda
   (senza scheda resta quella di prima, così i personaggi già visti restano visti). «Prova» e
   «Riempi» usano il modello del companion fuori dalla sua conversazione.
8. **Piccoli miglioramenti:** modalità fantasma (scorciatoia globale e voce dei menu; il
   personaggio non dichiara zone cliccabili ed è al 35%), grandezza da 0,5 a 2 con un cursore,
   stato «saluta» (Pino ha un rametto che saluta; i VRM alzano la mano), «carezza» con un tocco
   nel quarto alto del personaggio, VRM che si stiracchia da annoiato, sorpreso con un filo di
   felice.
9. **Non fatto:** il bottone per aprire nell'app la sessione di un agente pianificato annunciato
   (resta «Apri l'app» con il doppio clic); le misure di RAM e GPU (punto F.4) restano da fare
   nell'app installata.
10. **Da provare dal vivo:** gli interventi spontanei e i promemoria con un modello vero, il
    "non disturbare" con un gioco o una videochiamata, la memoria con un modello che usa gli
    strumenti (Gemma 3 non li ha nel template).

### Misure, camminata, sedute e gesti (01-12-2026)

1. **«Modifica altezza»** nel menu del tasto destro: altezza e larghezza per personaggio
   (`CompanionSettings.sizes`, da 0,5 a 3, moltiplicate per la grandezza), cambiate solo da
   `Core::set_character_size`; un'anteprima (`companion_try_size`) ridimensiona la finestra
   senza salvare. Con misure diverse l'immagine si allunga (`object-fit: fill`) e la tela del
   VRM pure (si disegna con le proporzioni di sempre e il CSS la stira).
2. **Camminata:** velocità in altezze del personaggio al secondo (immagini come prima, 42 px a
   grandezza 1; VRM 0,25), con un passo diverso per ogni camminata (0,85–1,15), mezzo secondo
   per prendere il passo e una pausa per girarsi al bordo. Il VRM fa un ciclo del passo vero
   (`gait` in `vrmPose.ts`): ginocchio piegato in volo, piede che si alza in punta, bacino che
   ruota e scende tra un passo e l'altro, busto e braccia al contrario; ampiezza e ritmo
   (`stride`) seguono la strada fatta, così i piedi non scivolano. I passi entrano ed escono
   in modo dolce.
3. **Sedute:** cinque modi (`sit`, `sitWatch` di lato verso il centro dello schermo,
   `sitCross`, `sitSide`, `sitHug`), estratti quando si siede e di nuovo ogni 100 secondi.
   Per i personaggi a immagini sono stati facoltativi che ricadono su `sit`; Pino non li
   disegna.
4. **Gesti:** `[saluta]`/`[wave]` e `[indica]`/`[point]` (con `:x,y` in percentuale di quello
   che ha visto), nel prompt di sistema (indicare solo con la vista accesa) e tolti dal
   fumetto e dalla lettura. Un messaggio che comincia con un saluto fa salutare subito. Il
   gesto vale anche mentre pensa o parla. Il punto si calcola sulla zona scelta per «Guarda»
   o sullo schermo intero; il VRM alza il braccio da quella parte (indice teso, altre dita
   chiuse) e lo guarda. Stato `point` facoltativo per le immagini, che ricade su `talk`.
5. **Da provare dal vivo:** le pose nuove (sedute e indicare) e la camminata sono calcolate,
   non ancora viste su più modelli VRM: gli angoli stanno in `vrmPose.ts` per ritoccarli.

### Si accorge dello schermo e sguardo con il mouse fermo (01-12-2026)

1. **«Si accorge quando sullo schermo cambia qualcosa»** (`InitiativeSettings.screen_notice`,
   spento di base): ogni 60 secondi, se potrebbe parlare e l'utente è al PC, un colpo
   d'occhio (`screen::glimpse`): lo schermo ridotto a 48×27 grigi, con le stesse regole della
   cattura (pausa, esclusioni), che resta in memoria e non va a nessun modello. Se la media
   della differenza dei grigi dall'ultimo guardato supera 14 (su 255), è un'occasione
   `Noticed`: una cattura vera e un messaggio che chiede di commentare solo se c'è qualcosa di
   davvero interessante, altrimenti `[silenzio]`. Probabilità 40/70/100% secondo la
   frequenza, almeno 12 minuti fra due di queste e le solite regole dell'iniziativa.
2. **Sguardo:** dopo 7 secondi di mouse fermo il VRM non lo segue più: guarda te (45%) o un
   punto di lato, in alto o in basso, per qualche secondo (`nextGlance`); il mouse che si
   muove lo riporta subito a seguirlo.

