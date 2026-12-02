# 0039 — Sintesi vocale in file: dal testo a MP3 e WAV

**Stato:** accettata e realizzata (02-12-2026). Gli esiti delle verifiche e i dettagli
decisi durante la realizzazione sono in "Esito delle verifiche". Riusa i motori di voce dell'[ADR 0032](0032-voce-in-chat.md)
(voci di Windows, sherpa-onnx con voci Piper) e la pulizia del testo della lettura in chat.

## Contesto

L'app sa già leggere ad alta voce: le voci di Windows e le voci Piper producono l'audio in
memoria (campioni a 22.050 Hz per Piper), che finisce subito all'altoparlante. L'utente vuole
anche **creare file audio**: incollare o aprire un testo, sceglierne la voce e salvare un MP3
(o un WAV) da ascoltare altrove o condividere.

Mancano due cose: una pagina per farlo e un **codificatore MP3** (symphonia, usato per la
trascrizione, decodifica e basta). Sui codificatori:

- **Media Foundation** di Windows ha un codificatore MP3 di sistema: niente da scaricare né
  da compilare, nessuna licenza da rispettare. Esiste solo su Windows, e manca nelle edizioni
  "N" senza il Media Feature Pack;
- **LAME** (`mp3lame-encoder`, compilato nel nucleo) va ovunque ma è LGPL: dentro un'app
  Apache 2.0 porta obblighi in più e una build più pesante.

## Decisione

### Pagina "Sintesi vocale"

- Nuova pagina **Sintesi vocale** nella barra laterale, subito dopo **Trascrizione**, come
  quella una pagina sola per tutto (scelta dell'utente del 02-12-2026).
- Il testo si **incolla** o si **apre da un file** `.txt` o `.md` (UTF-8). Il Markdown si
  ripulisce come nella lettura in chat (`speech_text::to_speech`): blocchi di codice e
  tabelle annunciati e saltati, link e immagini letti per nome. Limite di 200.000 caratteri
  (circa 3-4 ore di parlato), detto nella pagina.
- **Voce:** di base quella delle Impostazioni → Voce per la lingua del testo (dedotta come in
  chat, o scelta a mano: italiano, inglese). Si può sceglierne un'altra solo per questo file,
  tra le voci di Windows e le voci Piper scaricate. Velocità come nelle impostazioni.
- Accanto alla voce scelta la pagina ricorda la sua **licenza**, e se vieta l'uso commerciale
  (Miro, Ryan, Lessac): un file creato si condivide più facilmente di una lettura in chat.
- **Ascolta** legge l'inizio del testo (le prime frasi) per provare voce e velocità prima di
  creare il file.
- **Crea file** chiede dove salvarlo (nome proposto dalle prime parole) e il formato:
  **MP3** (di base, 128 kbps) o **WAV** (16 bit, alla frequenza della voce, senza perdita).

### Come si crea il file

- Il testo si divide in frasi (`speech_text::sentences`) e si sintetizza **una frase alla
  volta**; tra i paragrafi c'è una pausa un po' più lunga. L'avanzamento si mostra ("frase 120
  di 800", tempo stimato) e si può **interrompere** tra una frase e l'altra.
- L'audio si scrive **mentre si crea**, in un file `.part` accanto alla destinazione,
  rinominato alla fine: la memoria non cresce con la lunghezza del testo. Se si interrompe o
  qualcosa va storto, il `.part` si cancella.
- I lavori vanno **in coda**, uno alla volta, su un **thread suo** con la sua istanza della
  voce: la lettura in chat e la voce del companion non aspettano mai un file lungo. Una voce
  Piper caricata due volte costa circa 64 MB di RAM in più finché il lavoro dura; la voce del
  lavoro si chiude a coda vuota.
- Niente lascia il PC (GE-3): sintesi e codifica sono locali.

### Codifica

- **MP3 con Media Foundation** (scelta dell'utente del 02-12-2026), dal nucleo con il crate
  `windows` già in uso, dietro un'interfaccia sostituibile. Se il codificatore non c'è
  (Windows N senza Media Feature Pack), l'errore lo dice, spiega come aggiungerlo e offre il
  WAV.
- **WAV** scritto dal nucleo, senza dipendenze.
- **Linux**, quando arriverà: `libmp3lame` del sistema caricata con `libloading`, come
  sherpa-onnx; se manca, solo WAV. Nessun codificatore compilato dentro l'app.

### Strumento per i modelli

- Nuovo strumento **`create_audio`** (testo, percorso, voce facoltativa, formato), in chat,
  negli agenti e nel companion ("leggimi questo riassunto in un MP3").
- Il percorso segue le regole degli strumenti dei file ([ADR 0007](0007-strumenti-e-permessi.md),
  percorsi relativi dell'[ADR 0021](0021-completamento-1-0-0.md)) e chiede **sempre la
  conferma**, come scrivere un file; la conferma mostra percorso, voce e lunghezza del testo.
- Il lavoro va nella stessa coda della pagina, che lo mostra; il modello riceve il percorso e
  la durata quando il file è pronto.
- Lo strumento si offre insieme agli strumenti sui file (serve una cartella concessa).
  "Chiede sempre la conferma, come scrivere un file" vuol dire: con la **stessa regola** di
  `write_file` (rischio "modifica"), quindi con il livello "Consenti modifiche ai file" non
  chiede.

### API locale

- **`POST /v1/audio/speech`**, compatibile con l'API di OpenAI: `input`, `voice` (l'id di una
  voce dell'app, o `auto` per quella della lingua del testo), `response_format` (`mp3` o
  `wav`), `speed`; `model` si accetta e si ignora. Risponde con il file. Stesso token e stesse
  regole dell'API locale ([ADR 0010](0010-api-locale-e-vscode.md)).
- **`GET /api/voices`** elenca le voci utilizzabili (id, motore, lingua, licenza).
- Anche questi lavori passano dalla coda; il limite di caratteri è lo stesso della pagina.

### Requisiti

- Nuovo requisito **CH-12** (creare file audio dal testo, in locale); la riga fuori
  perimetro diventa "Generazione di immagini, audio e video, salvo la lettura ad alta voce
  delle risposte e i file creati con la sintesi vocale".

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Scheda dentro la pagina Trascrizione (pagina "Audio") | Scelta dell'utente: pagina a parte, più facile da trovare |
| LAME compilato nel nucleo | LGPL dentro un'app Apache 2.0 e build più pesante; Media Foundation c'è già |
| ffmpeg per codificare | Un programma esterno in più da scaricare, già escluso per la trascrizione (ADR 0031) |
| Solo WAV | File 5-10 volte più grandi; MP3 è quello che si chiede per ascoltare e condividere |
| Riusare il thread della lettura in chat | Un file di un'ora bloccherebbe la lettura delle risposte e il companion |
| Tenere tutto l'audio in memoria e codificare alla fine | Ore di parlato sono centinaia di MB; scrivere mentre si crea non costa di più |

## Conseguenze

- Nuove funzioni del crate `windows` (Media Foundation) nel nucleo.
- Una seconda istanza della voce mentre si crea un file (RAM, non VRAM: tutto sul processore).
- Una pagina, uno strumento e due endpoint in più da tradurre e da provare.

## Esito delle verifiche (02-12-2026)

1. **Codificatore MP3 di Media Foundation**: c'è su Windows 11 (questo PC) e accetta audio
   PCM a 16 bit mono a 44,1 kHz con 128 kbps. Provato con un test automatico (3 s di audio
   scritti in un `.part` e riletti da symphonia con la durata giusta) e con una voce di
   Windows vera (7,6 s di parlato in 0,7 s). La frequenza della voce si ricampiona nel nucleo
   (`audio::Resampler`): 22.050 Hz (Piper) → 44.100, 16.000 e 24.000 → 48.000.
2. **Come lo si usa**: `IMFSinkWriter` da `MFCreateSinkWriterFromURL`, con
   `MF_TRANSCODE_CONTAINERTYPE` = MP3 perché il file ha l'estensione `.part` finché non è
   finito. Le funzioni di `mfplat.dll` e `mfreadwrite.dll` si caricano con `libloading`
   (solo da System32) invece di collegarle: nelle edizioni "N" senza Media Feature Pack
   quelle librerie mancano, e un collegamento diretto impedirebbe all'app di partire. Se
   mancano, l'errore lo spiega e propone il WAV.
3. **Condizioni d'uso delle voci di Windows**: non verificate. La pagina dice solo che si
   usano secondo la licenza di Windows e di controllarla prima di distribuire il file.

Dettagli decisi durante la realizzazione:

- Pause di 0,15 s dopo ogni frase e di 0,5 s dopo ogni paragrafo.
- Le righe spezzate a mano di uno stesso paragrafo (un `.txt` a 80 colonne, gli a capo
  morbidi del Markdown) si riuniscono prima di dividere in frasi; codice, titoli, elenchi,
  citazioni, tabelle e formule restano come sono.
- La voce del thread dei file si chiude dopo 30 s a coda vuota.
- I lavori dell'API scrivono in `tmp/sintesi-*` della cartella dati; il file si legge, si
  cancella e il lavoro si toglie dall'elenco. Se l'app si chiude di colpo, la manutenzione
  cancella i resti a coda vuota.
- Se chi aspetta se ne va (risposta interrotta, client dell'API che chiude), il lavoro si
  ferma.
- In `voice` (strumento e API) vale l'id di una voce, il suo nome ("Paola", "Microsoft
  Elsa") o una parola del nome ("Elsa"); `auto` e i nomi delle voci di OpenAI (`alloy`…)
  valgono "la voce della lingua del testo", così i programmi scritti per OpenAI funzionano
  senza modifiche.
- "Mostra nella cartella" apre in Esplora file il file del lavoro, con il percorso preso
  dal nucleo e mai dall'interfaccia.
- Su Linux, finché non arriva `libmp3lame`, l'MP3 dà un errore che propone il WAV.

## Da verificare per primo, quando si realizza (come era scritto)

1. Che il codificatore MP3 di Media Foundation ci sia su Windows 11 e quali frequenze accetti
   in ingresso (probabilmente solo 32, 44,1 e 48 kHz: in quel caso l'audio della voce si
   ricampiona nel nucleo prima di codificarlo) e quali bitrate in mono.
2. Il modo più semplice di usarlo dal nucleo (`IMFSinkWriter` verso un file `.mp3`, o la
   trasformazione da sola con il file scritto a mano).
3. Le condizioni d'uso delle voci di Windows per i file creati, da mostrare come le licenze
   delle voci Piper.
