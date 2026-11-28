# 0032 — Voce in chat: premi e parla, risposte lette ad alta voce

**Stato:** accettata (28-11-2026), non ancora realizzata. Dipende dalla trascrizione
dell'[ADR 0031](0031-trascrizione-audio.md). Le cose da verificare sono il primo passo
della realizzazione (vedi in fondo).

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

## Da verificare per primo, quando si realizza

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
