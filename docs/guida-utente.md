# Guida per l'utente

Questa guida spiega come usare PersonAIly Hub, dall'installazione al primo agente.
La versione inglese è in [user-guide.md](user-guide.md).

- [Installazione](#installazione)
- [Primo avvio](#primo-avvio)
- [Modelli locali](#modelli-locali)
- [Modelli cloud](#modelli-cloud)
- [Chat](#chat)
- [Agenti e permessi](#agenti-e-permessi)
- [Server MCP](#server-mcp)
- [Skill](#skill)
- [Plugin](#plugin)
- [Documenti consultabili](#documenti-consultabili)
- [Companion sul desktop](#companion-sul-desktop)
- [VS Code](#vs-code)
- [Backup, aggiornamenti e segnalazioni](#backup-aggiornamenti-e-segnalazioni)
- [Tastiera e accessibilità](#tastiera-e-accessibilità)
- [Problemi frequenti](#problemi-frequenti)

## Installazione

PersonAIly Hub 1.0 funziona su **Windows 10 e 11 a 64 bit**. Dalla pagina
[Releases](https://github.com/ThomasCaputo/personaily-hub/releases) scarica:

- `PersonAIly-Hub_<versione>_x64-setup.exe`, l'installatore (consigliato): non chiede i
  permessi di amministratore, aggiunge l'app al menu Start e riceve gli aggiornamenti;
- oppure `PersonAIly-Hub_<versione>_x64-portable.exe`, un solo file da avviare dove vuoi,
  senza installazione (gli aggiornamenti si scaricano a mano).

Se Windows SmartScreen avvisa che l'app è sconosciuta, scegli **Ulteriori informazioni →
Esegui comunque**, oppure controlla prima il file con `SHA256SUMS.txt`.

## Primo avvio

Alla prima apertura una breve configurazione guidata:

1. mostra la scheda video e la RAM del computer;
2. ti fa scegliere tra **un modello sul tuo computer** (gratuito e privato) e **un servizio
   cloud** (con la tua chiave API);
3. per il modello locale installa la versione giusta di llama.cpp (CUDA con una GPU NVIDIA,
   Vulkan con AMD e Intel) e propone un modello adatto alla memoria, da scaricare con un clic.

Puoi saltarla e farla più tardi: `Ctrl+K` → **Configurazione guidata del primo avvio**.

## Modelli locali

Tutto si gestisce nell'hub **Modelli e motori** (organizzato nei 3 tab *LLM*, *Audio e voci* e *Immagini e video*, caricati solo quando li apri). Nella barra laterale, comprimibile a rail di icone con gruppi espandibili, le altre aree sono divise in **Conversa** (*Chat*, *Confronto*), **Assistenti** (*Agenti*, *Companion*), **Studio creativo** (*Audio & Voce*, *Immagini e video*) e **Sistema** (*Modelli e motori*, *Conoscenza e estensioni*, *Impostazioni*). Le spiegazioni dettagliate si aprono dalle icone `ⓘ`.

- **Motore:** llama.cpp, il programma che esegue i modelli. L'app lo scarica e lo
  aggiorna; puoi tenere più varianti (CUDA, Vulkan, solo processore) e scegliere quale usare.
- **Cartelle:** le cartelle in cui tieni i file `.gguf`. Quelli scaricati dall'app finiscono
  in una di queste.
- **Scarica un modello:** cerca su Hugging Face, scegli una quantizzazione (Q4_K_M è un buon
  compromesso) e scarica. I download si possono interrompere e riprendere.
- **Caricare un modello:** apri la sua scheda, scegli i parametri e premi **Carica**.

**Dove sta il modello (collocazione).** Il modello e la sua memoria di lavoro (cache KV)
stanno **o tutti nella VRAM** (veloce) **o tutti nella RAM** (più lento, ma la RAM di solito è
di più). Prima di caricare l'app stima quanta memoria serve e ti avvisa se non basta. Per i
modelli troppo grandi per la VRAM c'è la collocazione **ibrida**: scegli quanti layer mettere
sulla GPU e il resto va in RAM.

**Contesto.** È quanta conversazione il modello riesce a leggere. Più è lungo, più memoria
serve. Sotto la chat una barra mostra quanto è pieno.

**Immagini.** Alcuni modelli leggono le immagini grazie a un file `mmproj`: scaricalo insieme
al modello e, al caricamento, spunta il componente visivo.

**Più veloce con MTP.** Alcuni modelli (come Gemma 4) hanno accanto una piccola «testa» di
previsione di più token (`mtp-….gguf`): propone i token successivi e il modello li controlla
tutti insieme, così risponde quasi il doppio più in fretta, con le stesse risposte. L'app la
riconosce da sola, la scarica insieme al modello e la usa di base; si spegne nella scheda del
modello, in **Accelerazione e aggiunte**. Lì trovi anche il **modello bozza** (un modello più
piccolo con lo stesso vocabolario, per i modelli senza testa MTP) e gli **adattatori LoRA**
che stanno accanto al modello. I file di supporto che non vanno con nessun modello sono elencati
in fondo ai modelli locali.

**Aggiornare llama.cpp.** In Modelli → Motore l'app ti dice se c'è una versione stabile più
recente di llama.cpp e la installa con **Aggiorna**, accanto a quella di prima, che resta: se
un modello non si carica più, elimina la versione nuova per tornare indietro.

**Scaricamento automatico.** In Modelli → Motore puoi far scaricare il modello dopo qualche
minuto senza uso, per liberare la memoria.

**Più modelli insieme.** Accendi **Più modelli locali insieme** in Modelli → Motore: da quel
momento **Carica** aggiunge il modello accanto a quelli già caricati, finché entra nella memoria
del tuo PC. L'app tiene sempre libero un margine per il sistema (il 5% della VRAM e il 10% della
RAM, con un minimo), quindi su un PC con più memoria ne entrano di più. Se vuoi un tetto,
scrivilo in **Al massimo**. Se un modello non entra, la sua scheda offre **Scarica gli altri e
carica**.

In **Modelli caricati** vedi ogni modello con la sua memoria. Uno è il **principale**: è quello
usato dove non ne scegli uno (le chat con «Il principale», gli agenti creati prima, `local`
nell'API, VS Code); di solito è l'ultimo che hai caricato, e puoi cambiarlo con **Rendi
principale**. In chat, nel confronto e negli agenti il selettore del modello elenca ogni modello
caricato per nome.

## Modelli cloud

In **Modelli → Provider cloud** aggiungi un servizio: Anthropic, oppure uno compatibile con
OpenAI (OpenAI, OpenRouter, Groq, Mistral, Google AI Studio…). Incolla la chiave API e
premi **Aggiorna modelli**.

- La chiave sta nel **Gestore credenziali di Windows**, mai in un file.
- Con i modelli di cui si conosce il prezzo l'app stima il costo di ogni risposta. Con
  Anthropic usa la memoria temporanea del servizio (prompt caching): le conversazioni lunghe
  e gli agenti costano molto meno.
- In **Impostazioni → Spesa cloud** puoi fissare un limite al mese e per conversazione.
- **Modelli di riserva:** una coda di modelli cloud da provare, in ordine, quando quello scelto
  dà un errore (per esempio "modello occupato" o "troppe richieste" con i piani gratuiti). La
  risposta riparte dal primo modello della coda che funziona; sopra la risposta un avviso dice
  chi ha risposto al posto di chi, e ogni messaggio porta il nome del suo modello. In
  **Impostazioni → Modelli di riserva** prepari la coda predefinita; ogni chat (menu "Riserva"
  sopra i messaggi) e ogni agente con un modello cloud (nel suo modulo) la segue, oppure ne ha
  una propria, che parte come copia di quella predefinita. Non vale nel confronto tra modelli.

## Chat

- Scegli il modello in alto; puoi cambiarlo a metà conversazione.
- **Invio** manda il messaggio, **Maiusc+Invio** va a capo, **Interrompi** ferma la risposta.
- **Allegati:** 📎 oppure trascina i file nella finestra (testo, PDF, immagini).
- **Modifica** un tuo messaggio o **Rigenera** l'ultima risposta: la versione vecchia resta e
  la ritrovi con le frecce ‹ ›.
- **Strumenti** (sopra i messaggi): file delle cartelle concesse, ricerca web, documenti.
  Il livello di permesso decide che cosa il modello può fare senza chiedere.
- **Esporta** salva la conversazione in Markdown (o in JSON, con tutti i rami).
- Il pannello a destra contiene i parametri (temperatura, top-p, contesto…), salvati per ogni
  modello, e il prompt di sistema, che invece è della conversazione: ognuna ha il suo e una
  nuova parte vuota. Anche il modello scelto resta legato alla conversazione e si ritrova
  riaprendola. I preset con nome (parametri e prompt) si esportano e importano. La
  conversazione del companion fa eccezione: risponde sempre il suo personaggio, anche se gli
  scrivi dalla Chat, e il prompt di sistema si cambia dalla pagina Companion.
- **Parametri solo per questa chat:** con la casella in cima ai parametri accesa, temperatura,
  top-p e gli altri valgono solo per la conversazione aperta (partono da quelli del modello e
  li cambi senza toccare le altre chat); una ramificazione se li porta dietro. Spenta,
  tornano quelli del modello.
- **Confronto:** la pagina omonima manda lo stesso messaggio a due modelli affiancati. Le due conversazioni sono temporanee: con «Salva come conversazione» (o «Salva entrambe») le tieni nella chat, le altre si cancellano con «Nuovo confronto» o chiudendo l'app.

## Agenti e permessi

Un **agente** è un assistente che lavora da solo su un compito: legge e scrive i file delle
sue cartelle, usa il terminale (PowerShell) e gli strumenti dei server MCP.

1. In **Agenti → Agenti** creane uno: nome, modello, istruzioni, cartelle di lavoro,
   strumenti e livello di permesso.
2. In **Sessioni → Nuovo compito** scegli l'agente e scrivi il compito.
3. Segui ogni passo: messaggi, strumenti usati, file toccati. Puoi mettere in **pausa**,
   **fermare** o rispondere all'agente per farlo continuare.

**Permessi.** Tre livelli:

| Livello | Senza chiedere | Chiede conferma |
|---|---|---|
| Chiedi sempre | leggere | scrivere, modificare, comandi |
| Consenti modifiche ai file | leggere, scrivere, modificare | comandi |
| Consenti tutto | tutto | — |

Quando l'agente chiede conferma vedi esattamente che cosa farebbe: **Consenti** (una volta),
**Consenti sempre in questa sessione** o **Nega**. Fuori dalle cartelle concesse non si va,
a nessun livello.

**Punto di ripristino.** Prima di ogni sessione l'app fotografa le cartelle dell'agente (serve
git installato): con **Annulla le modifiche** le riporti com'erano.

**Limiti.** *Passi massimi* ferma l'agente dopo un certo numero di giri; *token massimi per
passo* interrompe un passo troppo lungo (succede con i modelli locali piccoli) e fa riprovare
l'agente in breve.

**Deleghe.** Un agente può affidare parti del compito ad altri agenti scelti da te; ognuno
lavora con le sue cartelle e i suoi permessi.

**Agenti che cooperano.** Ogni agente può avere un **suo modello locale**: sceglilo nel
selettore del modello, anche fra quelli non ancora caricati («Da caricare quando parte»).
Quando l'agente parte, l'app carica il suo modello se non c'è, purché entri accanto agli altri.
Così puoi avere, per esempio, un coordinatore con Qwen2.5 7B che affida pezzi del lavoro ad
aiutanti con un modello più piccolo. Se il coordinatore affida più pezzi nello stesso turno, gli
aiutanti lavorano **insieme** e i resoconti tornano tutti insieme. Gli aiutanti devono avere un
modello che sa usare gli strumenti (per esempio Qwen2.5): l'app avvisa se il modello non li
supporta.

### Agenti pianificati

Un agente può lavorare da solo a un orario o a intervalli: per esempio ogni mattina alle 8, o
ogni 6 ore. In **Agenti → Pianificazioni** (o con **Pianifica** sulla scheda dell'agente)
scegli l'agente, scrivi il compito per intero e decidi quando: una volta, ogni giorno (anche
solo in certi giorni) oppure ogni tot ore.

- **Modello locale.** Se l'agente usa un modello locale, scegli quale: si carica all'ora
  stabilita e si scarica a lavoro finito, se l'aveva caricato la pianificazione e nessun altro
  l'ha usato nel frattempo. Se c'è già caricato un altro modello, la pianificazione **aspetta**
  che tu lo scarichi, oppure lo **sostituisce** appena nessuno lo sta usando, come preferisci.
  Dopo un'ora di attesa salta.
- **Nessuno a confermare.** Mentre lavora da solo, l'agente non può chiederti niente: ciò che
  chiederebbe conferma viene **rifiutato**. Il modulo ti dice quali azioni verranno rifiutate
  con i permessi attuali dell'agente; per consentirle, cambia i permessi dell'agente.
  Rispondendo all'agente in una sessione pianificata, le conferme tornano a chiedersi.
- **Esito.** Ogni esecuzione è una sessione normale, con il segno "pianificata": la trovi in
  **Sessioni** con passi, file toccati e punto di ripristino. Una notifica di Windows ti dice
  com'è andata (sempre, solo se qualcosa va storto, o mai). **Esegui ora** prova il compito
  subito, con le stesse regole.
- **App chiusa o PC spento.** Le pianificazioni girano finché l'app è accesa, anche solo
  nell'area di notifica. Con **Avvia con Windows** l'app parte da sola all'accesso, senza
  finestra. Un'esecuzione persa si recupera una volta appena l'app si riaccende, oppure si
  salta, a tua scelta; il PC non viene risvegliato dalla sospensione.

## Server MCP

I server [MCP](https://modelcontextprotocol.io) aggiungono strumenti alle chat e agli agenti
(GitHub, browser, database…). Si configurano in **Impostazioni → Server MCP**:

- **Server noti:** un elenco di server diffusi da aggiungere con un clic (alcuni chiedono di
  completare un percorso o un token);
- **Programma su questo computer (stdio):** un comando come `npx -y @nome/server`;
- **Server a un indirizzo (HTTP):** l'indirizzo `https://…` di un server remoto. Per farti
  riconoscere scegli:
  - **Intestazioni**, con un token scritto da te (di solito `Authorization: Bearer <token>`);
  - **Accesso dal browser (OAuth)**, per i servizi come Notion o Linear: salva, premi
    **Accedi**, poi **Apri nel browser** e completa l'accesso nella pagina del servizio. L'app
    rinnova il token da sola; **Esci** lo cancella. I servizi che non permettono all'app di
    registrarsi da sola (per esempio GitHub) chiedono di registrare un'app OAuth tua, con
    indirizzo di ritorno `http://127.0.0.1/callback`, e di scriverne il Client ID nel modulo.

Variabili d'ambiente, intestazioni e token di accesso stanno nel Gestore credenziali. **Prova** avvia il
server e mostra i suoi strumenti. Poi, nell'editor dell'agente, spunta i server da usare. Se il
server offre delle risorse (documenti, file), l'agente le può elencare e leggere. Gli strumenti
MCP chiedono sempre conferma, salvo con «Consenti tutto».

**In chat:** apri il menu **Server MCP** nella barra degli strumenti sopra i messaggi e spunta
i server di quella conversazione. Partono con il messaggio successivo e restano accesi mentre
chatti; dopo 10 minuti senza messaggi si chiudono e ripartono quando servono. In chat ogni
strumento MCP chiede conferma finché non scegli **Consenti sempre in questa conversazione** per
quello strumento: «Consenti tutto nelle cartelle» non li copre.

**Comandi `/`:** se i server della conversazione offrono dei prompt (testi pronti, a volte con
argomenti), scrivi `/` all'inizio del messaggio: compare l'elenco, che si restringe mentre
scrivi. Scegli con le frecce e Invio (o con un clic), compila gli eventuali argomenti e il
testo del prompt finisce nella casella del messaggio, da rivedere e inviare. Se il server sa
suggerire i valori di un argomento, mentre scrivi compare un elenco sotto la casella: scegli con
le frecce e Invio (o con un clic), oppure continua a scrivere.

## Skill

Una skill è un insieme di istruzioni pronte per un certo compito (scrivere un verbale, rivedere
un testo con le tue regole…), nel formato aperto `SKILL.md`, lo stesso di Claude: le skill
già scritte per altri programmi funzionano anche qui. Si gestiscono in **Impostazioni → Skill**:

- **Nuova skill:** scrivi nome (lettere minuscole, cifre e trattini), quando usarla e le
  istruzioni;
- **Importa una cartella** o **Importa un .zip:** una skill con il suo `SKILL.md` ed eventuali
  file di supporto (modelli, esempi);
- la casella accanto a ogni skill la accende o la spegne; **Modifica** cambia lo `SKILL.md`.

Poi, in chat o negli agenti, accendi lo strumento **Skill**: il modello vede solo nome e
descrizione delle skill accese e, quando la richiesta corrisponde, carica le istruzioni e i
file che gli servono. Leggere una skill non chiede conferma; tutto il resto (file, web,
terminale) segue i permessi di sempre. Importa solo skill di cui ti fidi: il modello segue
le loro istruzioni come se le avessi scritte tu. Le skill entrano nei backup.

## Plugin

Un plugin è un pacchetto con skill, server MCP, agenti e comandi `/`, nel formato dei plugin di
Claude Code: quelli già pubblicati si installano così come sono. In **Impostazioni → Plugin**
scegli **Importa una cartella** o **Importa un .zip**. L'app copia il plugin, crea le sue parti e
mostra gli avvisi, per esempio le variabili di un server da completare o le parti che non supporta
(come gli *hooks*).

- Le **skill** compaiono tra le skill, accese.
- I **server MCP** compaiono tra i server: nessuno parte finché non lo scegli in una conversazione
  o in un agente.
- Gli **agenti** compaiono nella pagina Agenti, senza cartelle: sceglile prima di usarli.
- I **comandi** compaiono nel menu `/` di ogni conversazione: scegline uno, scrivi gli eventuali
  argomenti e il testo finisce nella casella del messaggio.

Skill e server di un plugin portano il segno «plugin …» e si tolgono solo con **Disinstalla**,
che elimina tutto ciò che il plugin aveva creato. Reinstallare un plugin già presente lo sostituisce:
le modifiche fatte ai suoi server e agenti si perdono. Un plugin si fida come un programma:
installa solo quelli di cui ti fidi. I plugin entrano nei backup.

## Documenti consultabili

In **Impostazioni → Documenti consultabili** scegli un modello di embedding (per esempio
nomic-embed-text o multilingual-e5, in formato GGUF) e le cartelle da indicizzare (tra
quelle concesse). Poi, in chat o negli agenti, accendi lo strumento **Documenti**: il modello
cerca i brani più vicini alla domanda. Tutto resta sul tuo computer.

## Trascrizione

La pagina **Trascrizione** (nella barra laterale) trascrive file audio sul tuo computer con
whisper.cpp: le registrazioni non vengono mandate a nessun servizio.

1. In fondo alla pagina, in **Motore**, installa whisper.cpp: la versione per GPU NVIDIA
   (circa 700 MB, lavora anche sul processore) o quella solo processore (circa 20 MB). Per
   le GPU AMD e Intel whisper.cpp non pubblica una versione per Windows: si usa il processore.
2. In **Modelli** scarica un modello. Quello **consigliato per questo PC** è segnato:
   **Parakeet**, il più veloce sia sulla GPU sia sul processore. Ogni modello dice
   quante lingue conosce, se traduce e quanta memoria usa:
   - **Parakeet TDT 0.6B v3** (NVIDIA): il più veloce, 25 lingue europee (italiano
     compreso), riconosce da solo la lingua, non traduce;
   - **large-v3-turbo** (anche compresso, q8_0 e q5_0): veloce e preciso in 99 lingue, non
     traduce;
   - **large-v3**, **medium** e **small** (anche compressi): traducono in inglese; large-v3 è
     il più preciso ma lento, small il più leggero.

   Con **Aggiungi un file…** usi un modello `ggml-….bin` che hai già.
3. Premi **Scegli file audio…** e scegli uno o più file MP3, M4A/AAC, FLAC, OGG Vorbis o
   WAV. Si trascrivono uno alla volta; al termine **Salva .txt**, **Salva .srt** (sottotitoli
   con i tempi) o **Copia il testo**.

In **A cosa servono** scegli un modello per ogni uso: i file di questa pagina, gli audio
allegati in chat (di base lo stesso dei file) e la traduzione in inglese (di base il migliore
tra quelli scaricati che sanno tradurre: i turbo e Parakeet non traducono).

In **Opzioni** puoi fissare la lingua (più affidabile con file corti o rumorosi; Parakeet la
riconosce sempre da solo), tradurre in inglese, tenere acceso il **filtro VAD**, che salta le
parti senza voce (evita le frasi inventate su musica e silenzi lunghi e rende più veloci i
file con molte pause; si scarica da solo, 885 KB, con il primo modello Whisper) e, con la
versione NVIDIA, scegliere se usare la GPU o sempre il processore. Sulla GPU
il modello sta accanto ai modelli di chat caricati: se non c'è posto, la trascrizione lo dice
e offre **Trascrivi sul processore**. Le registrazioni lunghe si dividono in pezzi da circa
10 minuti, tagliati nelle pause. Il modello resta in memoria finché lavora e si chiude da solo
dopo 5 minuti senza trascrizioni.

**In chat** puoi anche allegare (o trascinare) un file audio: si trascrive subito, con
l'avanzamento sull'allegato, e **Invia** aspetta che finisca. Al modello arriva il testo,
quindi funziona con qualsiasi modello, locale o cloud; nella conversazione resta il testo,
non l'audio.

## Voce

In chat puoi **parlare** invece di scrivere e **sentire** le risposte. Tutto resta sul tuo
computer: la voce la trascrive Whisper (serve la pagina **Trascrizione** pronta, con
whisper.cpp e un modello) e l'audio non si salva.

- **Premi e parla**: tieni premuto il pulsante del **microfono** accanto alla casella (o il
  tasto **F9**) e parla; quando lo lasci, il testo arriva nella casella, da rivedere e
  inviare. Il microfono è acceso solo mentre tieni premuto: il pulsante diventa rosso e
  l'anello intorno segue la tua voce. Una registrazione dura al massimo 5 minuti.
- **Risposte lette ad alta voce**: se il messaggio l'hai detto a voce, la risposta si legge
  da sola, frase per frase mentre arriva. Sotto ogni risposta c'è il pulsante **Leggi ad
  alta voce**; **Ferma la lettura** la interrompe, e la lettura si ferma anche quando premi
  il microfono, invii un altro messaggio o cambi conversazione. Blocchi di codice, tabelle e
  formule non si leggono: si annunciano.
- Se Windows nega il microfono all'app, l'errore offre **Apri le impostazioni del
  microfono**: in **Privacy e sicurezza → Microfono** consenti l'accesso alle app desktop.

In **Impostazioni → Voce** scegli:

- la **voce per l'italiano** e quella **per l'inglese** (la lingua di ogni risposta si
  capisce dal testo), con **Prova** per sentirla. Di base si usano le voci di Windows, già
  installate; su un Windows in italiano di solito sono solo italiane, quindi per le risposte
  in inglese serve una voce inglese;
- le **voci Piper**, più naturali, da scaricare (25–64 MB l'una): Paola, Miro e Riccardo in
  italiano, Amy, Ryan e Lessac in inglese. Lavorano sul processore, quindi non tolgono
  memoria della scheda video ai modelli. Con la prima voce si scarica anche il motore,
  sherpa-onnx (8 MB). Prima del download l'app mostra la **licenza** della voce: alcune
  vietano l'uso commerciale;
- la **velocità** della lettura, il **microfono** e l'**altoparlante**;
- la **scorciatoia** da tenere premuta per parlare (clicca il campo e premi il tasto o la
  combinazione; **Nessuna** la toglie);
- **Invia subito dopo aver parlato** (spenta di base) e **Leggi da sola le risposte ai
  messaggi detti a voce** (accesa di base).

**Dettatura** (Impostazioni → Voce): di base la dettatura usa **Parakeet in memoria**, un
modello da scaricare una volta (circa 490 MB, insieme a sherpa-onnx se manca) che gira sul
processore. Si carica mentre tieni premuto il microfono, resta in memoria mentre usi la voce
e si chiude dopo 5 minuti senza dettature. Funziona anche mentre la pagina Trascrizione sta
trascrivendo un file, e l'audio non passa dal disco. Riconosce da solo 25 lingue europee.

Finché non lo scarichi, se scegli "Lo stesso degli audio allegati in chat" o se nella pagina
Trascrizione hai fissato una lingua che Parakeet non conosce, la dettatura usa il modello
degli audio allegati in chat, nella lingua della trascrizione, senza tradurre. In quel caso,
mentre si trascrive un file, la dettatura non è disponibile finché il file non è finito.

Gli audio allegati in chat passano davanti ai file in coda nella pagina Trascrizione: partono
appena finisce il lavoro in corso.

## Sintesi vocale

La pagina **Sintesi vocale** (nella barra laterale, dopo Trascrizione) legge un testo con
le voci dell'app e lo salva in un file **MP3** o **WAV**, da ascoltare altrove o
condividere. Tutto avviene sul tuo computer.

1. **Incolla** il testo o **apri un file** `.txt` o `.md` (in UTF-8), fino a 200.000
   caratteri (circa 3-4 ore di parlato). Il Markdown si legge come in chat: blocchi di
   codice e tabelle si annunciano e si saltano.
2. Scegli **lingua** (di base si riconosce dal testo), **voce** (di base quella di
   Impostazioni → Voce per quella lingua) e **velocità**. Accanto a una voce Piper c'è la
   sua **licenza**: Miro, Ryan e Lessac non permettono l'uso commerciale del file.
3. **Ascolta l'inizio** fa sentire le prime frasi; **Crea il file…** chiede dove salvarlo,
   in **MP3** (128 kbps, di base) o **WAV** (senza perdita, circa 5 volte più grande).

I file si creano uno alla volta, una frase dopo l'altra, con l'avanzamento e il tempo che
manca; **Interrompi** ferma il lavoro e cancella il file a metà. La lettura in chat e la
voce del companion non aspettano i file lunghi. A file finito, **Mostra nella cartella** lo
apre in Esplora file.

L'MP3 usa il codificatore di Windows: nelle edizioni "N" di Windows serve il **Media
Feature Pack** (Impostazioni → App → Funzionalità facoltative); senza, si può salvare in
WAV.

**Dai modelli**: con gli strumenti sui file accesi e una cartella concessa, un modello può
creare un file audio con lo strumento **create_audio** ("leggimi questo riassunto in un
MP3"), dentro le cartelle concesse e con la stessa conferma della scrittura di un file.

**Dall'API locale**: `POST /v1/audio/speech` funziona come quello di OpenAI (`input`,
`voice`, `response_format` `mp3` o `wav`, `speed`) e risponde con il file; `voice` è il
nome o l'id di una voce dell'app (elenco con `GET /api/voices`), oppure `auto`.

## Companion sul desktop

Un personaggio che vive sul desktop, in una finestra trasparente sempre in primo piano. Si
accende dalla pagina **Companion** (o dal menu dell'icona nell'area di notifica) e torna da
solo all'avvio dell'app.

- **Cosa fa:** cammina lungo il bordo basso dello schermo, si siede, si annoia e si
  addormenta quando il PC è inattivo (il tempo si sceglie, anche "mai"); quando torni si
  sveglia contento. I clic passano alle finestre sotto, tranne sul personaggio.
- **Spostarlo:** trascinalo dove vuoi e resta lì, anche dopo un riavvio. Lasciato vicino al
  bordo basso torna a camminare; "Passeggia da solo" si spegne dalla pagina o dal suo menu.
- **Il suo menu:** tasto destro sul personaggio (apri l'app, passeggia, modifica altezza,
  nascondi). Doppio clic apre PersonAIly Hub.
- **Modifica altezza:** dal menu del tasto destro, due cursori per altezza e larghezza del
  personaggio (dal 50% al 300%), che cambia mentre li muovi e si salva con «Salva». Ogni
  personaggio ha le sue misure; si moltiplicano per la Grandezza della pagina. Con
  «Mantieni le proporzioni» spento il personaggio si allunga o si allarga.
- **Si siede in modi diversi:** di lato girato verso lo schermo a guardare quello che fai, a
  gambe incrociate, su un fianco appoggiato a una mano, abbracciando le ginocchia, o con le
  ginocchia su; ogni tanto cambia posizione. Con un personaggio a immagini servono le
  immagini di quegli stati (se mancano usa quella da seduto).
- **Gesti:** se il tuo messaggio comincia con un saluto («Ciao», «Buongiorno», «Hey»…) ti
  saluta con la mano mentre pensa alla risposta; il modello può salutare anche da sé con
  `[saluta]`. Quando commenta qualcosa che ha visto sullo schermo può indicarlo con
  `[indica]` o `[indica:x,y]` (x e y in percentuale della schermata): un personaggio VRM
  alza il braccio verso quel punto e lo guarda; uno a immagini mostra l'immagine «Indica», se
  ce l'ha.
- **Non si vede nelle catture dello schermo:** né nelle tue né, più avanti, in quelle che
  farà lui per guardare lo schermo.

### Personaggi

Ogni personaggio è un pacchetto: una cartella con `companion.json` e le sue immagini. Pino,
il pino ghiacciato di base, è sempre disponibile.

- **Farsene uno:** **Duplica** Pino (o un altro) e poi **Modifica**: nome, descrizione,
  autore, condizioni d'uso, carattere e un'immagine per ogni stato (fermo, cammina, seduto,
  annoiato, dorme, trascinato, ascolta, pensa, parla, bocca aperta e chiusa, felice, triste,
  sorpreso, non guardo), più emozioni con il nome che vuoi. Vanno bene PNG, GIF, WebP, SVG e
  JPEG, anche animati, fino a 20 MB l'uno. Serve solo "Fermo": gli altri stati, se mancano,
  usano un'immagine vicina.
- **Importarlo:** da una cartella o da un `.zip`. Il carattere di un personaggio fatto da
  altri è un prompt che il modello seguirà: l'app te lo mostra prima di usarlo. Le
  condizioni d'uso scritte dall'autore si leggono nella scheda.
- **Condividerlo:** **Esporta** lo salva in un `.zip` da dare a chi vuoi. I personaggi
  entrano nei backup.
- **Il formato** di `companion.json`:

```json
{
  "format": 1,
  "name": "Neve",
  "description": "…",
  "author": "…",
  "license": "condizioni d'uso",
  "personality": "Sei Neve, …",
  "avatar": {
    "type": "images",
    "walkFacing": "right",
    "states": { "idle": "fermo.png", "walk": "cammina.gif", "happy": "felice.webp" },
    "emotions": { "arrabbiato": "rosso.png" }
  },
  "voice": { "type": "piper", "model": "voce/model.onnx", "tokens": "voce/tokens.txt", "rate": 1.0 }
}
```

`walkFacing` dice da che parte guarda l'immagine del cammino (`left`, `right` o `front`):
l'app la specchia quando cammina dall'altra. La voce può essere una delle voci dell'app
(`{"type": "app", "engine": "windows", "id": "…"}` oppure `"engine": "piper"` con l'id del
catalogo) o una voce Piper/VITS **nel formato di sherpa-onnx** messa nel pacchetto: il
modello `.onnx` (con i metadati di sherpa-onnx), `tokens.txt` e, se vuoi, la cartella
`espeak-ng-data` (`"espeakData"`); senza, l'app usa quella di una voce Piper scaricata. Una
voce Piper "grezza" (`.onnx` con `.onnx.json`) va prima convertita con lo script di
sherpa-onnx.

### Personaggi 3D (VRM)

Un modello **VRM** (il formato aperto degli avatar 3D; se ne fa uno gratis con VRoid
Studio) diventa un personaggio 3D. **Importa un modello VRM** sceglie un file `.vrm` (VRM 0.x
o 1.0, fino a 250 MB): l'app ne fa un pacchetto, con il nome e l'autore scritti nel modello;
poi aggiungi carattere e voce come per ogni altro personaggio.

- **Cosa fa:** respira e ondeggia appena, sbatte le palpebre, segue il mouse con la testa e
  con gli occhi, si gira verso dove cammina (con passi veri: ginocchia, piedi, bacino e
  braccia che si muovono insieme, al ritmo della strada che fa), si siede e si addormenta, penzola quando lo
  trascini, e capelli e vestiti si muovono con la fisica del modello (anche quando la
  finestra si sposta). Mentre parla la bocca segue la voce; mentre pensa guarda in alto;
  quando non guarda lo schermo chiude gli occhi e gira la testa.
- **Emozioni:** felice, triste e sorpreso usano le espressioni del modello con lo stesso
  nome, se le ha. In **Modifica** puoi sceglierne un'altra per ciascuna, o aggiungere
  emozioni con il nome che vuoi legate a un'espressione del modello (il modello le userà
  come `[arrabbiato]`). **Cambia il modello…** sostituisce il `.vrm` e tiene il resto.
- **Condizioni d'uso:** quelle scritte dall'autore nel modello si leggono nella scheda (chi
  può usarlo, uso commerciale, ridistribuzione e così via). L'app non le controlla:
  rispettarle tocca a te.
- In `companion.json` un personaggio VRM ha
  `"avatar": {"type": "vrm", "file": "model.vrm", "emotions": {"arrabbiato": "angry"}}`.
- Il modello lo disegna three.js, che si carica solo con un personaggio VRM. Un personaggio
  3D usa più memoria e scheda video di uno a immagini; la sua finestra è più alta, perché il
  personaggio è in piedi.

### Parlare con il companion

- **Scrivergli:** clicca il personaggio: si apre il fumetto con la casella del messaggio.
- **A voce:** tieni premuta la sua scorciatoia, parla e lascia (premi e parla, come in
  chat). Di base è **F10** e funziona con qualunque app in primo piano; nella pagina
  Companion puoi sceglierne un'altra, oppure usare la stessa della chat (F9): in quel caso
  vale per il companion solo quando PersonAIly Hub non è in primo piano.
- **Il modello** si sceglie nella pagina Companion (locale o cloud). Un modello locale va
  caricato prima: il companion non lo carica da solo.
- **Una conversazione sola**, che continua nel tempo: la trovi anche nella Chat come
  «Companion · nome». Lì scegli i suoi strumenti; le conferme arrivano nel fumetto
  («Consenti» / «Rifiuta»). Quando diventa troppo lunga, la riassume.
- **La voce:** con «Legge le risposte ad alta voce» acceso risponde a voce, con la voce del
  personaggio (o quella scelta in Impostazioni → Voce) e la bocca segue il suono. «Ferma»
  nel fumetto interrompe risposta e lettura.
- **Emozioni:** il modello può iniziare la risposta con `[felice]`, `[triste]`, `[sorpreso]`
  o un'emozione in più del personaggio: l'app la toglie dal fumetto e la mostra sul
  personaggio. Nella Chat il segno resta visibile.

### Fargli vedere lo schermo

- **Su richiesta:** «Guarda» nel fumetto (manda anche quello che hai scritto) o «Guarda lo
  schermo» nel suo menu: lo schermo si scurisce e **trascini un rettangolo** sulla zona da
  fargli vedere; un clic o Invio manda tutto lo schermo, Esc annulla.
- **A parole** («guarda qui»): guarda da solo **tutto lo schermo** dove sta lui.
- **Serve un modello che vede le immagini**, per esempio un modello locale caricato con il
  suo componente visivo (mmproj). Se il suo non le vede, scegli un modello «occhi» che
  descrive lo schermo a parole. Di base lo schermo lo vedono solo i modelli locali: per un
  modello cloud va permesso apposta, perché la schermata esce dal PC.
- **Le catture non si salvano:** restano in memoria e nel contesto ci sono solo le ultime
  (2 di base); nella conversazione resta «[Schermata delle 14:32]».
- **Non guardare:** per 15 minuti, un'ora o finché non lo dici, dal fumetto, dal suo menu,
  dall'area di notifica o chiedendoglielo. Finché dura l'app non cattura niente; se gli
  chiedi di riprendere, l'app chiede a te la conferma.
- **Programmi e titoli esclusi:** se una di quelle finestre è visibile, la cattura non si fa
  (di base i gestori di password più comuni). Riduce il rischio ma non lo annulla: per le
  cose delicate usa la pausa.

### Quando parla da solo

Nella pagina Companion, sezione **Iniziativa**:

- **Quanto spesso** (mai, raramente, normale, spesso) e **quante volte al giorno** al massimo.
  Sotto ogni intervento spontaneo ci sono **Meno spesso** e **Non ora** (zitto per un'ora).
- **Ore di silenzio** (di base dalle 23 alle 8) e **non disturbare**: con un gioco, un video,
  una presentazione o una videochiamata a schermo intero tace, non guarda e non legge; puoi
  accenderlo anche a mano per 30 minuti, un'ora o due, dal fumetto, dal suo menu, dall'area
  di notifica o dalla pagina.
- **Di che cosa parla:** ti saluta quando torni dopo una pausa lunga, ti avvisa prima delle
  pianificazioni e quando un agente pianificato ha finito, ti propone una pausa dopo un'ora o
  due di uso continuo, commenta lo schermo ogni tanto (spento di base). Con «Si accorge
  quando sullo schermo cambia qualcosa» (spento di base) ogni minuto dà un colpo d'occhio, una
  miniatura in grigi che non lascia il PC: se lo schermo è cambiato parecchio lo guarda
  davvero e lo commenta solo se c'è qualcosa di interessante (al massimo ogni 12 minuti).
  Quando il mouse resta fermo per qualche secondo, un personaggio VRM smette di seguirlo e
  si guarda un po' intorno, o guarda te. Se lo permetti, sa il
  **nome** del programma in primo piano, mai il titolo.
- **Non carica mai un modello da solo:** se il suo modello locale non è caricato, aspetta. Con
  un modello cloud ogni intervento conta nel limite di spesa. Se non ha niente da dire, non
  compare nulla. Nella Chat questi messaggi sono segnati «Di sua iniziativa».
- **Promemoria:** «ricordami tra 20 minuti di…», «alle 18:30…». All'ora giusta te lo dice lui;
  se è nascosto o in «non disturbare», arriva una notifica di Windows. La pagina li elenca e li
  cancella.

### Memoria

- **Memoria generale** (Impostazioni → Memoria): ciò che tutti i modelli ricordano di te da una
  conversazione all'altra. La leggono e la scrivono da soli quando scoprono qualcosa di utile, o
  quando glielo chiedi («ricordati che…», «che cosa ricordi di me?», «dimentica…»); ogni
  ricordo salvato o tolto si vede nella conversazione, e la puoi scrivere e correggere tu. È
  accesa per tutti i modelli, agenti compresi: si spegne per conversazione nella barra degli
  strumenti, o per agente.
- **Memoria del personaggio** (pagina Companion): ciò che quel personaggio ricorda del
  rapporto con te. Ogni personaggio ha la sua e legge anche quella generale. Esportando un
  personaggio la memoria resta a te, salvo sceglierla apposta.

### Scheda del personaggio

Modificando un personaggio c'è la **scheda**: chi è, temperamento e tratti, come parla
(lunghezza delle risposte, emoji, lingua, esempi di battute), che rapporto ha con te, i suoi
limiti e quanto è chiacchierone. Tutto facoltativo: l'app la trasforma nel prompt di sistema.
Sotto, **Altro sul carattere** accoglie in testo libero quello che non sta nei campi (o tutto
il carattere, per chi preferisce scriverlo a modo suo, come nei personaggi importati): nel
prompt va prima della scheda. **Mostra il prompt che ne esce**, **Prova** (una domanda al modello senza
toccare la sua conversazione) e **Riempi da una descrizione** (la scrive il modello del
companion da due righe; rileggila prima di salvare).

### Modalità fantasma e grandezza

- Una **scorciatoia** (nella pagina Companion) o la voce dell'area di notifica rendono il
  personaggio trasparente ai clic e quasi invisibile, per lavorare sotto di lui.
- La **grandezza** si sceglie con un cursore da 0,5 a 2.
- Un tocco sulla testa è una carezza: un personaggio VRM chiude gli occhi contento.

## VS Code

Installa `personaily-hub-vscode_<versione>.vsix` (in VS Code: **Estensioni → ⋯ → Installa da
VSIX…**). L'estensione usa l'app, o da sola il nucleo senza finestra (`app-server`), se l'app è
chiusa.

- Pannello chat con le conversazioni dell'app e il file aperto come contesto.
- `Ctrl+Alt+I` chiede una modifica alla selezione: arriva come diff da accettare o rifiutare.
- Agenti da avviare e seguire, con le conferme come notifiche.
- Completamento del codice in linea con un modello locale per il codice (per esempio
  Qwen2.5-Coder), spento di base.

Indirizzo e token dell'API locale sono in **Impostazioni → API locale**: servono anche ad
altri programmi compatibili con OpenAI.

## Backup, aggiornamenti e segnalazioni

- **Impostazioni → Backup dei dati:** salva conversazioni, agenti, impostazioni, preset, skill, plugin e
  personaggi del companion in un `.zip`; **Ripristina da un backup** lo rimette al riavvio. Le chiavi API restano nel Gestore credenziali.
- **Impostazioni → Aggiornamenti:** l'app controlla all'avvio se c'è una versione nuova, la
  scarica, ne verifica la firma e la installa. Il controllo si può spegnere.
- **Impostazioni → Segnalare un problema:** **Copia le informazioni diagnostiche** prepara un
  testo da allegare a una segnalazione, senza chiavi, conversazioni né nome utente.
- I dati stanno in `%APPDATA%\dev.personaily.hub`.

## Tastiera e accessibilità

- `Ctrl+K` apre la tavolozza dei comandi: pagine, nuova conversazione, esportazione, tema,
  ricerca nelle conversazioni.
- `Tab` all'apertura porta al collegamento **Vai al contenuto**.
- Nella lista delle conversazioni `F2` rinomina quella selezionata.
- Nelle richieste di conferma i pulsanti si raggiungono con `Tab`; `Esc` chiude tavolozza e
  configurazione guidata.
- I lettori di schermo annunciano la risposta del modello quando è completa, gli errori e le
  richieste di permesso. Il tema chiaro e quello scuro rispettano i contrasti WCAG AA.

## Problemi frequenti

**Il modello non entra in memoria.** Riduci il contesto, scegli la cache KV `q8_0` (già
predefinita), una quantizzazione più piccola o la collocazione in RAM / ibrida.

**Il modello è lento.** Se è in RAM è normale; in VRAM, controlla l'avviso "sconfina nella
RAM": vuol dire che la VRAM non basta e il driver sta usando la memoria di sistema.

**Un agente locale si incastra.** Con modelli piccoli succede che ripeta lo stesso percorso
per minuti: il limite di token per passo lo ferma. Aiuta anche dare all'agente una sola
cartella e un compito preciso.

**SmartScreen avvisa a ogni installazione.** Gli eseguibili non sono ancora firmati con un
certificato Authenticode; la firma degli aggiornamenti invece è sempre controllata.
