# 0035 — Corsia della voce: dettatura separata dalla coda dei file, Parakeet in memoria con sherpa-onnx

**Stato:** accettata e realizzata (30-11-2026), da provare nell'app con il modello scaricato
(vedi "Esito della realizzazione"). Estende la voce in chat
dell'[ADR 0032](0032-voce-in-chat.md) e l'uso "Voce" previsto dall'[ADR 0034](0034-modelli-e-usi-della-trascrizione.md).
Serve al companion dell'[ADR 0033](0033-companion-desktop.md).

## Contesto

Oggi le trascrizioni hanno **una sola coda**: un lavoro alla volta, file della pagina
Trascrizione, audio allegati in chat e dettatura insieme. Rileggendo voce e trascrizione
(30-11-2026) l'utente ha chiesto se si possono fare più trascrizioni insieme, mettendo le
cose leggere sul processore e quelle pesanti sulla GPU. Fatti raccolti:

- **La dettatura rinuncia se si trascrive un file** ("Si sta trascrivendo un file…", ADR
  0032). In chat è un fastidio; per il companion, che si usa a voce, sarebbe un blocco vero:
  mentre trascrivi una conferenza non potresti parlargli.
- **Con Parakeet la dettatura costa soprattutto il caricamento del modello.** Misurato il
  30-11-2026 con `parakeet-cli` (b5907) su una frase di 5 s: circa 1,5 s sulla RTX 3060 e
  2 s sull'i5-14400F, testo identico. `parakeet-cli` non ha un server: ricarica il modello a
  ogni frase e legge solo file, quindi la frase detta passa per un attimo dal disco.
- **Più file insieme guadagnano poco.** Sulla GPU Parakeet trascrive 11 minuti in 12 s:
  due file insieme si dividono la stessa GPU. Sul processore un lavoro usa già 8 thread, e
  due insieme se li dividono. Un file sulla GPU e uno sul processore danno circa il 20% su
  una coda di file. Ogni `whisper-server` in più tiene una sua copia del modello (circa
  2 GB di VRAM per large-v3 accanto ai modelli di chat).
- **sherpa-onnx è già nell'app** per le voci Piper (ADR 0032), come libreria caricata con
  la sua API in C. La stessa libreria riconosce il parlato e legge **Parakeet TDT 0.6B v3**
  (`sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8`, tipo `nemo_transducer`: encoder, decoder e
  joiner in int8, circa 490 MB da scaricare e 640 MB estratti, dalla release `asr-models`
  di sherpa-onnx; dati da ricontrollare quando si realizza). La build scaricata dall'app
  gira solo sul processore.

## Decisione

### Due corsie

- **Coda dei file**: la pagina Trascrizione e gli audio allegati in chat, uno alla volta,
  come oggi, con `whisper-server` o `parakeet-cli` sulla GPU o sul processore (ADR 0031 e
  0034). Gli **allegati in chat passano davanti** ai file della pagina, perché bloccano
  l'invio: prendono il turno successivo, senza fermare il lavoro già al lavoro.
- **Corsia della voce**: la dettatura (e poi il companion) ha un suo motore e **non aspetta
  mai la coda dei file**. È fatta per l'audio breve detto al microfono (al massimo 5 minuti,
  il limite della registrazione).

### Il motore della corsia della voce

- **Parakeet TDT 0.6B v3 int8 con sherpa-onnx, in memoria, sul processore.** Si carica alla
  prima dettatura (o mentre si tiene premuto il pulsante, come oggi si prepara Whisper),
  resta caricato mentre si usa la voce e si chiude dopo 5 minuti senza dettature, come la
  voce Piper. L'audio va al modello dalla memoria: **niente file sul disco**.
- **Sul processore** perché per una frase breve basta (vedi le misure), lascia la VRAM ai
  modelli di chat e alla coda dei file, e non intralcia mai un file sulla GPU. Usa al massimo
  4 thread, così un file sul processore e la dettatura non si tolgono tutto a vicenda; il
  numero si fissa dopo le misure.
- Si usa la stessa libreria sherpa-onnx delle voci Piper (stessa versione, stessa cartella):
  chi l'ha già scaricata non scarica il motore di nuovo. Il modello è un download a parte, con
  dimensione e impronta scritte nel codice (ADR 0006), in `models/voice-asr/`.
- Nella pagina Trascrizione, l'uso **Voce** (ADR 0034) offre questo modello come prima
  scelta ("Parakeet in memoria, per la dettatura"), con il pulsante per scaricarlo. Di base
  la voce usa lui, se è scaricato.

### Quando il modello non c'è o non va bene

- **Senza il modello scaricato** la dettatura funziona come oggi (ADR 0032): usa il modello
  degli allegati in chat attraverso la coda dei file, e rinuncia se un file è al lavoro.
  L'errore propone di scaricare il modello della voce.
- **Con una lingua fissata fuori dalle 25 di Parakeet**, o un modello Whisper scelto
  apposta per l'uso Voce, la dettatura torna anch'essa alla strada di oggi.
- La dettatura **non traduce**, come oggi.

### Che cosa non cambia

- I file restano con whisper.cpp: la sua build CUDA è molto più veloce della build di
  sherpa-onnx, che gira solo sul processore. Nessuna trascrizione di file in parallelo.
- Premi e parla, scorciatoia, testo nella casella, invio e lettura automatici: come nell'ADR
  0032.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| Più trascrizioni di file insieme, con un server per lavoro | Poco guadagno (vedi Contesto), una copia del modello per processo in VRAM, e un controllo della memoria per più processi: molta complessità per circa il 20% sulle code di file |
| Dettatura con `parakeet-cli` o `whisper-server` in un secondo processo, sul dispositivo lasciato libero dal file | Risolve l'attesa, ma ricarica il modello a ogni frase (1,5-2 s), passa ancora dal disco, e con la GPU va ricontrollata la VRAM a ogni dettatura |
| sherpa-onnx anche per i file | La build scaricata va solo sul processore: Parakeet sulla GPU con whisper.cpp è circa 5 volte più veloce. La build CUDA di sherpa-onnx è molto più grande |
| Un allegato in chat che ferma un file a metà, tra un pezzo e l'altro, e lo riprende dopo | Serve mettere in pausa e riprendere un lavoro con il suo server; passare davanti al turno successivo copre il caso comune |
| `whisper-stream` (dettatura continua di whisper.cpp) | Ascolta di continuo e legge il microfono da sé con SDL: contro premi e parla e contro l'audio nel nucleo dell'ADR 0032 |
| Whisper in memoria per la voce (`whisper-server` dedicato sul processore) | Turbo sul processore va a circa 1,5 volte il tempo reale: circa 8 s per una frase di 5 s |

## Conseguenze

- Un download in più, facoltativo (circa 490 MB), e chi usa Parakeet anche per i file ha lo
  stesso modello due volte, in due formati (ggml per whisper.cpp, ONNX per sherpa-onnx).
- Mentre si usa la voce il modello occupa RAM (circa 1 GB da misurare), finché non si chiude
  dopo 5 minuti senza dettature.
- Altre strutture in Rust ricalcano `c-api.h` di sherpa-onnx (il riconoscitore offline), da
  ricontrollare a ogni cambio di versione, come quelle della sintesi.
- La dettatura non passa più dal disco quando usa questo modello, e risponde in meno tempo.
- Il companion (ADR 0033) potrà ascoltare anche mentre si trascrive un file.

## Da verificare per primo, quando si realizza

1. Le strutture del riconoscitore offline in `c-api.h` di sherpa-onnx 2.0.3 e che la
   libreria `win-x64-shared-MT-Release-lib` già usata le esporti.
2. Nome, dimensione e impronta dell'archivio del modello nella release `asr-models`.
3. Tempo di una frase di 5 s sull'i5-14400F con il modello già caricato, e con un file che
   intanto si trascrive sul processore; da lì il numero di thread.
4. RAM occupata dal modello caricato.
5. Che il testo sia lo stesso di `parakeet-cli` sulle stesse frasi (punteggiatura, numeri
   scritti in cifre).

## Esito della realizzazione (30-11-2026)

1. **Strutture in C.** Le strutture del riconoscitore offline ricalcano `c-api.h` della
   v2.0.3 (`SherpaOnnxOfflineRecognizerConfig` e tutte quelle che contiene). Per esserne
   certi si è compilato `c-api.h` con MSVC x64 e se ne sono lette dimensioni e posizioni dei
   campi usati (624 byte la configurazione, 504 quella del modello…): una prova in Rust le
   confronta con le strutture dell'app, anche quelle della sintesi, che coincidono. La
   configurazione resta a zero salvo encoder, decoder, joiner, simboli, thread, `cpu` e
   `greedy_search`, come nell'esempio ufficiale `nemo-parakeet-c-api.c`: frequenza e
   dimensioni le legge dal modello. Del risultato si legge solo il testo.
2. **Modello.** `sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2`, 487.211.443 byte,
   impronta SHA-256 dalla release `asr-models` (API di GitHub). Si estrae in
   `models/voice-asr/parakeet-tdt-0.6b-v3-int8`; i file si cercano per nome (`encoder*`,
   `decoder*`, `joiner*` `.onnx` e `tokens.txt`). Licenza mostrata prima del download:
   CC BY 4.0 (NVIDIA).
3. **Dove si sceglie.** In **Impostazioni → Voce → Dettatura**, non nella pagina
   Trascrizione: download, licenza e cancellazione stanno accanto a quelli delle voci Piper
   e di sherpa-onnx, con lo stesso meccanismo. La scelta è "Parakeet in memoria (consigliato)"
   oppure "Lo stesso degli audio allegati in chat".
4. **Ripiego.** Se il modello non si carica (libreria o file rovinati), l'errore va nel
   registro e la dettatura usa la strada di prima invece di fermarsi.
5. **Thread:** al massimo 4 (la metà dei processori logici, se è meno).
6. **Allegati in chat prima dei file.** Un file della pagina che prende il turno mentre un
   allegato aspetta glielo lascia e si rimette in coda; chi si rimette in coda torna dietro
   gli altri nello stesso ordine. Nessun lavoro si ferma a metà.
7. **Non provato dal vivo:** la libreria scaricata non si può caricare dalla sessione di
   sviluppo (lo blocca il controllo di sicurezza, come per la 0032), quindi tempi, RAM e
   testo vanno misurati nell'app (punti 3, 4 e 5 della lista qui sopra).

## Rimandato

Riconoscimento di chi parla con sherpa-onnx, conversazione a mani libere (con il VAD di
sherpa-onnx), parola di attivazione per il companion.
