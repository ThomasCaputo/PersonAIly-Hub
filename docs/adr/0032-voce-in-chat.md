# 0032 — Voce in chat: premi e parla, risposte lette ad alta voce

**Stato:** accettata (28-11-2026), realizzata il 29-11-2026. Dipende dalla trascrizione
dell'[ADR 0031](0031-trascrizione-audio.md). La corsia della voce dell'[ADR 0035](0035-corsia-della-voce.md)
la separa dalla coda dei file. Gli esiti delle verifiche e i dettagli decisi
durante la realizzazione sono in "Esito delle verifiche".

## Contesto

Dopo la trascrizione dei file, l'utente vuole parlare con l'app e sentirne le risposte.
Più avanti la voce servirà anche al companion sul desktop, che lavora con la finestra
dell'app chiusa, quindi microfono e altoparlante non possono dipendere dalla finestra.

I requisiti mettevano fuori perimetro la "generazione di audio": la lettura delle risposte
è generazione di audio, quindi questo ADR restringe quella voce. Restano fuori musica,
effetti e voci clonate.

Sui motori di sintesi (verificato il 28-11-2026 sulle pagine delle release):

- **Piper** oggi è `OHF-Voice/piper1-gpl` (GPL) e pubblica solo pacchetti Python: niente
  eseguibile per Windows da far scaricare all'app;
- **sherpa-onnx** (`k2-fsa/sherpa-onnx`, v2.0.3 del 22-11-2026) ha build per Windows x64
  con impronta SHA-256, circa 27 MB nella versione Release con le librerie condivise, e
  legge le voci Piper (VITS) oltre ad altri modelli. Gira sul processore;
- le **voci di Windows** (Elsa e Cosimo per l'italiano, tra le altre) ci sono già su ogni
  PC e si usano dalle API di sistema.

## Decisione

### Audio nel nucleo

- Microfono e riproduzione stanno **nel nucleo**, in Rust con **cpal** (Windows, Linux e
  macOS dietro la stessa interfaccia, come chiede GE-2), non nella finestra. Così la voce
  funziona anche a finestra chiusa e il companion la riuserà così com'è.
- L'interfaccia manda solo comandi (inizia, smetti, leggi, ferma) e riceve gli eventi
  (livello del microfono, testo riconosciuto, lettura iniziata e finita).

### Premi e parla

- Nella casella del messaggio c'è un pulsante **microfono**: tienilo premuto (o tieni
  premuta una scorciatoia da tastiera dell'app) e parla; quando lo rilasci la registrazione
  finisce. La scorciatoia si sceglie nelle impostazioni.
- Il microfono è acceso **solo** mentre il pulsante è premuto, e l'interfaccia lo mostra
  chiaramente (pulsante rosso, livello della voce). Non c'è ascolto in sottofondo.
- La registrazione (16 kHz mono, in memoria, al massimo 5 minuti) va a Whisper con la
  lingua scelta per la trascrizione. **L'audio non si salva**: resta solo il testo.
- Il testo finisce **nella casella**, da rivedere e inviare. Con l'impostazione "Invia
  subito dopo aver parlato" (spenta di base) parte da solo.
- La prima frase dopo un po' di silenzio aspetta il caricamento del modello Whisper (che si
  chiude dopo 5 minuti senza uso, ADR 0031); mentre si usa la voce resta caricato.
- Se Windows nega il microfono all'app, l'errore lo dice e porta alle impostazioni di
  privacy del sistema.

### Lettura delle risposte

- Sotto ogni risposta del modello c'è il pulsante **"Leggi"** (e "Ferma" mentre legge).
- Se il messaggio l'hai **detto con il microfono**, la risposta si legge **da sola**.
  L'impostazione "Leggi da sola le risposte ai messaggi detti a voce" è accesa di base.
- Si legge **frase per frase mentre la risposta arriva**: la voce parte con la prima frase
  completa, senza aspettare la fine.
- Si legge il testo, non il Markdown: blocchi di codice, tabelle e formule si saltano e si
  annunciano ("segue un blocco di codice"); link e immagini si leggono per nome. Il
  ragionamento del modello e le chiamate agli strumenti non si leggono.
- La lettura si ferma con "Ferma", quando si preme il microfono, quando si invia un altro
  messaggio o si cambia conversazione.

### Due motori di voce

- **Voci di Windows**, di base: nessun download. Si usano le API di sistema dal nucleo,
  dietro un'interfaccia sostituibile (su Linux e macOS ci sarà il loro equivalente).
- **sherpa-onnx con voci Piper**, da scaricare: voci molto più naturali, anche in
  italiano. L'app scarica la build di sherpa-onnx fissata nel codice e le voci scelte da un
  elenco breve, sempre con dimensione e impronta controllate (come
  l'[ADR 0006](0006-download-modelli.md)), in `bin/sherpa-onnx/` e `models/voices/`. Gira
  **sul processore**: la VRAM resta ai modelli. Prima di scaricare una voce l'app ne mostra
  la licenza, che cambia da voce a voce.
- In Impostazioni → Voce si scelgono motore e voce **per lingua** (una per l'italiano, una
  per l'inglese), la velocità e il dispositivo del microfono e dell'altoparlante. La lingua
  della risposta si deduce dal testo; nel dubbio vale la lingua dell'interfaccia.

### Dati, permessi e API

- Niente lascia il PC (GE-3): trascrizione e sintesi sono locali.
- Nessuno strumento per gli agenti e nessun endpoint nell'API locale per ora; il companion
  li aggiungerà con il suo ADR.
- Nuovo requisito **CH-11**; la riga "Generazione di immagini, audio e video" dei requisiti
  diventa "salvo la lettura ad alta voce delle risposte".

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Microfono e voce nella finestra (API del browser in WebView2) | Più semplice, ma funziona solo a finestra aperta e il companion dovrebbe rifare tutto nel nucleo |
| Solo le voci di Windows | Nessun download, ma suonano meccaniche; restano come scelta di base |
| Solo sherpa-onnx | Al primo uso bisognerebbe scaricare motore e voce prima di sentire qualcosa |
| Piper direttamente | Oggi esiste solo come pacchetto Python: l'app dovrebbe portarsi dietro Python |
| Kokoro come voce principale | Buono in inglese, debole in italiano; sherpa-onnx lo legge, quindi potrà entrare nell'elenco delle voci |
| Conversazione a mani libere già ora (l'app capisce da sola quando hai finito, la interrompi parlando) | Molto più lavoro (rilevamento del parlato, eco dell'altoparlante nel microfono); premi e parla copre l'uso di base |
| Voci cloud (OpenAI, ElevenLabs) | Manderebbero il testo fuori dal PC e costerebbero a ogni risposta; potranno essere una scelta esplicita |

## Conseguenze

- Un terzo motore da tenere aggiornato (sherpa-onnx), dopo llama.cpp e whisper.cpp, con le
  sue impronte.
- Dipendenze nuove nel nucleo: cpal per l'audio e le API vocali di Windows.
- La voce funziona solo dopo la trascrizione (ADR 0031): la si realizza dopo.

## Esito delle verifiche (29-11-2026)

1. **sherpa-onnx come libreria.** Si usa l'API in C (`sherpa-onnx-c-api.dll`), caricata con
   `libloading` alla prima voce Piper: la voce resta caricata tra una frase e l'altra e si
   chiude dopo 5 minuti senza letture. Si scarica la build **v2.0.3
   `win-x64-shared-MT-Release-lib`** (8,2 MB, impronta SHA-256 nel codice): solo le librerie,
   senza eseguibili, con il runtime di Visual C++ collegato dentro (MT), così non servono le
   librerie di Visual C++ sul PC. Le strutture in Rust ricalcano `c-api.h` di quella versione.
   L'archivio è un `.tar.bz2`: l'estrazione accetta solo file e cartelle (niente collegamenti)
   e rifiuta i percorsi che escono dalla cartella.
2. **Voci di Windows.** Le API WinRT (`Windows.Media.SpeechSynthesis`) vedono le voci
   "OneCore": su questo PC solo **Cosimo** ed **Elsa** (italiano). Zira (inglese) c'è solo
   per le vecchie API SAPI, e le voci "naturali" dell'Assistente vocale non ci sono. Quindi,
   senza una voce inglese, una risposta in inglese **non** si legge con una voce italiana:
   l'app dice di scaricarne una (o di aggiungerla in Windows).
3. **Voci Piper dell'elenco**, dalla release `tts-models` di sherpa-onnx (dimensioni e
   impronte nel codice):

   | Voce | Lingua | Dimensione | Licenza |
   |---|---|---|---|
   | Paola (medium), consigliata | italiano, femminile | 64 MB | CC0 1.0 |
   | Miro (high) | italiano, maschile | 64 MB | CC BY-NC-SA 4.0, non commerciale |
   | Riccardo (x_low) | italiano, maschile | 25 MB | M-AILABS Speech Dataset |
   | Amy (medium) | inglese, femminile | 64 MB | CC BY-SA 4.0 |
   | Ryan (medium) | inglese, maschile | 64 MB | CC BY-NC-SA 4.0, non commerciale |
   | Lessac (medium) | inglese, femminile | 64 MB | Blizzard Challenge 2013, non commerciale |

   Dii (italiano) è rimasta fuori: CC BY-NC-ND. Prima del download l'app mostra la licenza,
   con il collegamento, e dice se vieta l'uso commerciale.
4. **Latenza della prima parola con sherpa-onnx**: non misurata. La prova con la DLL appena
   scaricata, lanciata dalla sessione di sviluppo, è stata bloccata dal controllo di
   sicurezza; si misura nell'app vera.

Dettagli decisi durante la realizzazione:

- La dettatura usa il modello degli **audio allegati in chat** (ADR 0034), nella lingua
  della trascrizione e **senza tradurre**, anche se nella pagina Trascrizione la traduzione
  è accesa. Se il modello non entra nella VRAM libera, la dettatura va sul processore invece
  di fermarsi.
- **Con Parakeet l'audio passa dal disco per un attimo** (verificato rileggendo il codice il
  30-11-2026): `parakeet-cli` legge solo file, quindi la frase detta diventa un WAV in `tmp/`
  della cartella dati, cancellato appena c'è il testo (o alla ripartenza, se l'app si chiude
  di colpo). Con Whisper resta in memoria. Misurato su una frase di 5 s: circa 1,5 s sulla
  GPU e 2 s sul processore, quasi tutto caricamento del modello, che `parakeet-cli` rifà a
  ogni frase. Tenere Parakeet in memoria (per esempio con sherpa-onnx) toglierebbe sia il
  file sia l'attesa: da decidere con un ADR.
- Mentre si tiene premuto il pulsante l'app **prepara già Whisper** (avvia `whisper-server`
  se è spento), così la trascrizione parte appena si lascia.
- Se si sta trascrivendo un file, la dettatura non aspetta l'intero file: lo dice e rinuncia.
  Vale anche per un file arrivato mentre Whisper si preparava per la dettatura: prima la
  dettatura si metteva in coda dietro di lui e aspettava tutto il file (corretto il
  30-11-2026).
- La scorciatoia di base è **F9**, da tenere premuta con la finestra dell'app in primo piano;
  in Impostazioni → Voce se ne sceglie un'altra (anche con Ctrl, Alt, Maiusc) o nessuna.
- Un microfono negato da Windows si riconosce dall'errore di accesso o da una registrazione
  fatta solo di zeri; l'errore offre il pulsante per le impostazioni di privacy.
- La lettura riparte da capo con "Leggi" sotto ogni risposta, e in chat c'è il pulsante
  "Ferma la lettura" finché qualcosa si legge.

## Da verificare per primo, quando si realizza (come era scritto)

1. Come chiamare sherpa-onnx dal nucleo: la libreria condivisa caricata all'avvio della
   voce (preferibile, il modello resta caricato tra una frase e l'altra) o il suo
   eseguibile frase per frase.
2. Quali voci di Windows si vedono dalle API di sistema (le voci "naturali" dell'Assistente
   vocale potrebbero non esserci).
3. Dimensioni, qualità e licenze delle voci Piper italiane da mettere nell'elenco.
4. Quanto tarda la prima parola della risposta con sherpa-onnx sull'i5-14400F.

## Rimandato

Conversazione a mani libere, scorciatoia valida in tutto il sistema (servirà al
companion), voce negli agenti e nell'API locale, voci cloud, voci clonate.

## Correzione del 30-11-2026: sherpa-onnx torna alla 1.x

Nelle prove dal vivo le voci Piper non producevano audio: dalla v2.0.0 sherpa-onnx ignora
`espeak-ng-data` e vuole il testo già trasformato in fonemi da un programma esterno
(`phoneme_codepoints`). Invece di aggiungere un fonemizzatore, l'app scarica la **v1.13.8**
(10-09-2026), l'ultima 1.x, che usa ancora espeak-ng. Rispetto alla 2.0.3 cambiano due
strutture usate: Kitten non ha `lexicon` (e così tornano al loro posto `max_num_sentences` e
`silence_scale`) e il riconoscitore non ha `ctc_fst_decoder_config`. Le misure sono state
rifatte compilando `c-api.h` della v1.13.8 con MSVC x64 (608 byte il riconoscitore, 448 la
sintesi). Chi aveva la 2.0.3 vede le voci da scaricare di nuovo: il download prende solo
la libreria e cancella la versione vecchia. Passare alla 2.x vorrà dire fornire i fonemi.
