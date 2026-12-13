# 0040 — Immagini e video: creare e modificare con stable-diffusion.cpp o con i servizi cloud

**Stato:** accettata (03-12-2026), da realizzare in 6 fasi; fasi 1 e 2 fatte il 03-12-2026. Scelte dell'utente: una pagina
**"Immagini e video"**, creare e modificare sia immagini sia video, motore locale
**stable-diffusion.cpp**, anche i **servizi cloud** se l'utente vuole e può usarli, e
**nessun limite legato a un PC in particolare**: l'app si adatta all'hardware che trova.

## Contesto

L'app chatta, guarda le immagini (modelli con visione), trascrive e legge ad alta voce, ma
non **crea** immagini né video: è ancora tra le cose fuori perimetro dei requisiti. L'utente
vuole una pagina per creare e modificare foto e video con l'AI, in locale come il resto
dell'app, con la possibilità di passare a un servizio cloud quando il PC non basta o quando
serve una qualità che in locale non c'è.

Sul motore locale:

- **stable-diffusion.cpp** (leejet, licenza MIT) è per le immagini quello che llama.cpp è
  per il testo: C++, senza Python, modelli GGUF quantizzati, build per CUDA, Vulkan e CPU.
  Regge famiglie diverse (SD 1.x/2.x, SDXL, SD3.x, FLUX.1, Chroma, Qwen-Image, Z-Image, Wan
  per i video), modifiche guidate da istruzioni (Qwen-Image-Edit, FLUX.1 Kontext), inpainting
  e ingrandimento con ESRGAN. Ha uno `sd-server` oltre al programma a riga di comando.
- **ComfyUI** è più completo e arriva prima sui modelli nuovi, ma porta Python, PyTorch e
  diversi GB da installare e aggiornare: contro il modo in cui l'app gestisce già llama.cpp
  e whisper.cpp.

Quanto si riesce a fare dipende molto dal PC: con una GPU da 8-12 GB le immagini vanno bene e
i video sono pochi secondi a risoluzione media, in minuti; con 24 GB o più (o più GPU) si
usano i modelli più grandi a piena qualità, video più lunghi e risoluzioni più alte.

## Decisione

### Nessun limite fisso legato a un PC

- Come per i modelli di chat ([ADR 0029](0029-piu-modelli-locali.md)), l'app **non ha
  numeri fissi pensati per un PC medio**: risoluzione, durata dei video, numero di immagini
  per lavoro, modelli proposti e uso della memoria si decidono dalla **VRAM e dalla RAM
  rilevate**, con lo stesso margine.
- Gli unici limiti sono quelli **del modello** (le risoluzioni e le durate per cui è stato
  addestrato, dette nel catalogo) e **della memoria** del PC in uso. Sopra quelli consigliati
  dal modello si può andare lo stesso, con un avviso sulla qualità.
- Ogni modello del catalogo è disponibile su ogni PC: quelli che non entrano in memoria si
  mostrano con la stima di quanta ne serve e con l'offload proposto, mai nascosti.
- Le stime dei tempi si fanno sul PC dell'utente (dopo il primo lavoro con quel modello),
  non con valori scritti nel codice.

### Il motore locale

- Nuovo modulo `diffusion` nel nucleo, costruito come la gestione di whisper.cpp
  ([ADR 0031](0031-trascrizione-audio.md)) e di llama.cpp
  ([ADR 0002](0002-motore-locale-llama-server.md), [ADR 0038](0038-aggiornamento-llama-cpp.md)):
  build fissata nel codice, archivi con dimensione e impronta controllate prima
  dell'estrazione, installazione in `bin/stable-diffusion.cpp/<build>-<variante>`, e lo
  stesso pulsante di aggiornamento dell'ADR 0038.
- Varianti: **CUDA** (NVIDIA), **Vulkan** (AMD e Intel) e **CPU** (molto più lenta: la pagina
  lo dice con la stima dei tempi, senza vietare nulla).
- **Più GPU:** se il PC ne ha più d'una, si sceglie su quale lavorare, e un lavoro locale
  può andare su ogni GPU libera (la coda ne esegue uno per GPU).
- `sd-server` si avvia **solo quando serve** su una porta libera di `127.0.0.1` e si chiude
  dopo 5 minuti senza uso, come `whisper-server`. Ha il suo registro (`sd-server.log`) nella
  diagnostica. Se una funzione serve e `sd-server` non la offre (per esempio i video), si usa
  il programma `sd` per quel lavoro, con gli stessi file e la stessa coda.
- **Memoria:** il modello di immagini passa dallo stesso controllo dell'[ADR 0029](0029-piu-modelli-locali.md)
  (stima contro VRAM libera, con il margine). Se non entra, la pagina offre, in quest'ordine:
  **liberare la GPU** scaricando i modelli di chat finché il lavoro dura (ricaricati dopo, se
  erano caricati), **spostare parti sulla RAM** (encoder del testo e VAE sul processore,
  VAE a riquadri, offload) con un avviso sui tempi, oppure annullare. Niente si scarica da
  solo.

### I modelli

- I modelli di immagini e video sono **fatti di più file** (modello di diffusione, VAE, uno
  o più encoder del testo): non entrano nella libreria dei modelli di chat. Hanno una sezione
  a parte nella pagina, con un **catalogo scritto nel codice** (nome, uso, file, dimensioni,
  impronte, licenza, VRAM stimata) scaricato con il meccanismo dell'[ADR 0006](0006-download-modelli.md)
  in `models/diffusion/`. I file in comune (lo stesso VAE o encoder per più modelli) si
  scaricano una volta sola.
- Il catalogo mette in evidenza la **licenza** di ogni modello e se vieta l'uso commerciale
  (per esempio FLUX.1 dev e Kontext dev), come per le voci Piper dell'ADR 0039.
- Famiglie da cui scegliere il catalogo (nomi, quantizzazioni e dimensioni si fissano quando
  si realizza; questo ADR non le dà per buone):
  - **creare immagini:** un modello veloce proposto di base (Z-Image Turbo o FLUX.1 schnell,
    licenze libere), uno di qualità (Qwen-Image quantizzato o FLUX.1 dev) e SDXL per i molti
    modelli derivati che gli utenti hanno già;
  - **modificare immagini:** Qwen-Image-Edit (licenza libera) e FLUX.1 Kontext dev;
  - **ingrandire:** Real-ESRGAN ×4;
  - **video:** Wan 2.2 TI2V 5B (dal testo e dall'immagine) e Wan 2.x 14B, in più
    quantizzazioni fino alla piena precisione, e Wan VACE per modificare un video.
- Per ogni uso il catalogo **propone il modello e la quantizzazione migliori che entrano
  nella memoria rilevata**: su un PC con 12 GB sarà, per esempio, Wan 2.2 5B; su uno con 24 GB
  o più, Wan 14B a qualità più alta. Tutti gli altri restano scaricabili.
- Si può aggiungere un modello già scaricato scegliendo i suoi file (anche i modelli SDXL e
  SD 1.5 in `.safetensors`), e i **LoRA** di quei modelli, come per i LoRA della chat
  ([ADR 0037](0037-file-di-supporto-dei-modelli.md)).

### I servizi cloud

- Si usano i **provider già configurati** ([ADR 0005](0005-provider-cloud.md)), con le loro
  chiavi nel portachiavi. Per partire: **OpenAI** (API delle immagini: creare e modificare;
  API dei video) e **Google** (Gemini API: immagini con i modelli Gemini e video con Veo).
  Altri servizi si aggiungono dopo, con un modulo ciascuno, perché per immagini e video non
  esiste un'API comune come `/chat/completions`.
- In ogni scheda si sceglie **dove** lavorare: un modello locale o un modello cloud. Di base
  il locale; il cloud si usa solo se l'utente lo sceglie (GE-3).
- Prima di mandare qualcosa al cloud la pagina lo **dice chiaramente**: per le modifiche
  l'immagine o il video dell'utente lascia il PC. Per i **video cloud**, che costano molto, si
  chiede la conferma a ogni lavoro con durata e risoluzione; il costo si mostra solo se il
  servizio lo dà, senza stime inventate.
- I filtri sui contenuti dei servizi cloud sono i loro: un rifiuto si mostra con il messaggio
  del servizio.

### Pagina "Immagini e video"

- Nuova pagina **Immagini e video** nella barra laterale, dopo **Sintesi vocale**, con due
  schede: **Immagini** e **Video** (scelta dell'utente del 03-12-2026).
- **Immagini → Crea:** descrizione, cosa evitare (per i modelli che lo usano), formato
  (quadrato, verticale, orizzontale, o misura a mano entro i limiti del modello), quante
  immagini, seme (casuale o fisso), passi e guida con i valori consigliati dal modello già
  impostati; un'**immagine di partenza** facoltativa con quanto seguirla.
- **Immagini → Modifica:** si apre o si trascina un'immagine, poi:
  - **a parole** ("togli la persona sullo sfondo", "rendila notturna") con un modello di
    modifica;
  - **su una zona:** si dipinge la maschera con un pennello nella pagina e si descrive cosa
    metterci (inpainting);
  - **ingrandisci** ×2 o ×4;
  - **allarga** la tela su uno o più lati (outpainting).
- **Video → Crea:** dal testo, da un'immagine di partenza, o tra un primo e un ultimo
  fotogramma; durata e risoluzione entro quanto regge il modello scelto (la pagina dice i
  tempi stimati sul PC dell'utente dopo il primo lavoro).
- **Video → Modifica:** si apre un video, poi:
  - **ingrandisci** (fotogramma per fotogramma con ESRGAN);
  - **cambia lo stile o il contenuto** a parole (Wan VACE in locale, o un servizio cloud);
  - **continua** il video partendo dall'ultimo fotogramma.
  La durata che si può modificare in un colpo dipende dal modello e dalla memoria del PC e
  si calcola lì; un video più lungo si lavora **a pezzi** che si sovrappongono, uniti alla
  fine, senza un tetto fisso.
- **Galleria** in fondo alla pagina: ogni risultato con la sua descrizione, il modello e le
  impostazioni. **Rifai** (stesse impostazioni, seme nuovo o uguale), **Usa come partenza**
  (manda l'immagine a Modifica o a Video), **Mostra nella cartella**, **Elimina** (per id,
  con conferma).
- **Avanzamento:** passo per passo ("passo 12 di 30"), con l'anteprima quando il motore la
  dà, e **interrompi**.

### Come si lavora

- I lavori vanno **in coda**, come nell'ADR 0039: uno alla volta per GPU, perché due lavori
  di diffusione sulla stessa GPU si rallentano a vicenda. Un lavoro cloud non occupa la GPU e
  può andare accanto a uno locale.
- I risultati si salvano nella cartella dati, in `media/` (immagini PNG, video MP4), con una
  riga in archivio (tabella nuova) per descrizione, modello, impostazioni, seme e origine
  (locale o quale servizio). Si può scegliere un'altra cartella di destinazione nelle
  impostazioni.
- Nei PNG si scrivono descrizione e impostazioni nei metadati di testo, come fanno gli altri
  programmi: utile per rifare un'immagine, disattivabile nelle impostazioni per chi condivide
  le immagini.
- I file in lavorazione sono `.part` accanto alla destinazione, rinominati alla fine e
  cancellati se il lavoro si ferma; se l'app si chiude di colpo, la manutenzione cancella i
  resti a coda vuota.

### Video: decodifica e codifica senza ffmpeg

- Niente ffmpeg, come per la trascrizione e la sintesi vocale. I video si **leggono e
  scrivono con Media Foundation** di Windows, già caricata con `libloading` per l'MP3
  (ADR 0039): MP4 con H.264 in uscita; in entrata i formati che Windows sa aprire (MP4, MOV,
  e gli altri con i codec installati).
- Il nucleo dà al motore i fotogrammi del video da modificare e riceve i fotogrammi creati,
  che codifica in MP4. Nelle edizioni "N" senza Media Feature Pack i video non si leggono e
  si salvano come sequenza di PNG, con l'errore che spiega come aggiungere il pacchetto.
- **Linux**, quando arriverà: le librerie di sistema caricate con `libloading`, come per
  l'MP3; se mancano, sequenza di PNG.

### Strumenti per i modelli

- Nuovi strumenti **`create_image`** e **`edit_image`** (descrizione, immagine di partenza
  facoltativa, formato) in chat, negli agenti e nel companion. Usano il modello scelto nelle
  impostazioni della pagina (locale o cloud); il risultato compare in chat come
  un'immagine e va in galleria.
- Chiedono la conferma con la **regola di `write_file`** (rischio "modifica", come
  `create_audio`), e **sempre** se il modello scelto è cloud, perché costa e manda dati fuori.
- I video non hanno uno strumento all'inizio: durano minuti e occupano la GPU a lungo.
  Arriva dopo, se serve.

### API locale

- **`POST /v1/images/generations`** e **`POST /v1/images/edits`**, compatibili con l'API di
  OpenAI (`prompt`, `n`, `size`, `response_format` `b64_json`; `model` è l'id di un modello
  della pagina, o `auto` per quello scelto nelle impostazioni). Stesso token e stesse regole
  dell'API locale ([ADR 0010](0010-api-locale-e-vscode.md)). Dall'API si usano solo i
  **modelli locali**: un programma esterno non spende i soldi dell'utente sui servizi cloud.
- I lavori dell'API passano dalla stessa coda e non finiscono in galleria.

### Fasi

1. Motore (download, avvio, memoria), catalogo dei modelli, **Immagini → Crea** in locale,
   galleria. **Stop per la prova dal vivo dell'utente.**
2. **Immagini → Modifica** in locale (a parole, maschera, ingrandisci, allarga), LoRA.
3. **Servizi cloud** per le immagini (OpenAI, Google).
4. **Video → Crea** in locale con Wan e codifica MP4 con Media Foundation; video cloud.
5. **Video → Modifica** (ingrandisci, stile con VACE, continua).
6. Strumenti `create_image`/`edit_image` e API locale.

### Requisiti

- Nuovi requisiti **CH-13** (creare e modificare immagini, in locale o con un servizio cloud
  scelto dall'utente) e **CH-14** (creare e modificare video, idem). Fuori perimetro, la riga
  sulla generazione diventa "Generazione di audio, salvo la lettura ad alta voce delle
  risposte e i file creati con la sintesi vocale", e quella sui formati ammette
  `.safetensors` per i modelli di immagini e video.

## Alternative scartate

| Alternativa | Motivo |
|---|---|
| ComfyUI | Python, PyTorch e diversi GB da installare e tenere aggiornati; l'app gestisce già i motori C++ allo stesso modo |
| Solo servizi cloud | Contro GE-3 e contro il resto dell'app, che funziona tutta in locale |
| Solo locale | Scelta dell'utente: il cloud serve quando il PC non basta, soprattutto per i video |
| Due pagine "Immagini" e "Video" | Scelta dell'utente: una pagina con due schede |
| ffmpeg per leggere e scrivere i video | Un programma esterno in più, già escluso dagli ADR 0031 e 0039; Media Foundation c'è già |
| Modelli di immagini nella libreria dei modelli di chat | Sono fatti di più file e non si chattano; mescolarli confonde chi sceglie un modello |
| Limiti fissi pensati per una GPU da 12 GB | Scelta dell'utente: chi ha un PC più potente deve poterlo usare tutto |
| Servizi cloud anche dall'API locale | Un programma esterno potrebbe spendere i soldi dell'utente senza che lui lo veda |

## Conseguenze

- Un terzo motore C++ da scaricare, aggiornare e tenere d'occhio, accanto a llama.cpp e
  whisper.cpp.
- Modelli grandi sul disco (da qualche GB a oltre 15 GB l'uno) e la GPU occupata a lungo dai
  video: la pagina deve dire spazio e tempi prima di scaricare e di avviare.
- Nuove parti di Media Foundation nel nucleo (video in entrata e in uscita).
- Due moduli cloud nuovi (OpenAI e Google per immagini e video), una pagina grande, due
  strumenti e due endpoint da tradurre e da provare.

## Da verificare per primo, quando si realizza

1. Che cosa offre oggi `sd-server` (creare, modificare, maschere, video, avanzamento e
   anteprima, interruzione) e che cosa invece richiede il programma `sd`; quale build fissare
   e quali archivi Windows esistono (CUDA, Vulkan, CPU).
2. Il catalogo vero: modelli, quantizzazioni, file in comune, impronte, e come stimare la
   memoria che serve a ciascuno per risoluzione e durata (formula verificata su un PC di
   prova, valida per qualunque quantità di VRAM).
3. In che forma `sd` dà i fotogrammi di un video (file o immagini una per una) e come
   passarli a Media Foundation; che il codificatore H.264 accetti le risoluzioni di Wan.
4. Le API cloud del momento: endpoint, modelli, formati e limiti di OpenAI e di Google per
   immagini e video, e se danno il costo di un lavoro.

## Fase 2, come è stata fatta (03-12-2026)

- **Modelli del catalogo per uso.** Modificare a parole: Qwen-Image-Edit 2511 (Q4_K_M,
  Q8_0, Apache 2.0, con il proprio mmproj di Qwen2.5-VL) e FLUX.1 Kontext dev (Q4_K_M,
  Q8_0, licenza non commerciale). Rifare una zona e allargare: FLUX.1 Fill dev (Q4_K_S,
  Q8_0, non commerciale); vanno bene anche tutti i modelli per creare, perché `sd-server`
  applica la maschera con qualunque modello. Ingrandire: Real-ESRGAN x4plus (BSD 3-Clause,
  da `lllyasviel/Annotators`, impronta uguale a quella pubblicata su GitHub). Dimensioni e
  SHA-256 controllati il 03-12-2026. La pagina propone per ogni uso il modello che entra in
  questo PC, come per "Crea".
- **A parole**: l'immagine va al modello come riferimento (`ref_images`). **Su una zona**:
  la zona si dipinge nella pagina su una tela grande come l'immagine vera e arriva come PNG;
  il nucleo la salva in `media-masks/` (nome dall'impronta) e la richiesta tiene solo il
  nome del file, così "Rifai" funziona; le maschere che nessuna voce usa si cancellano dopo
  un giorno. **Allarga**: la tela si allarga ripetendo i bordi, la parte nuova è la maschera.
- **Misura di lavoro e risultato alla misura vera.** Zona e allarga lavorano a una misura
  vicina all'area di base del modello, con le proporzioni dell'immagine; il risultato
  torna alla misura originale e si fonde con l'immagine con un bordo sfumato, così fuori
  dalla zona i pixel restano quelli di prima. Le operazioni sulle immagini (PNG, JPEG,
  ridimensionamento, sfumatura in tempo lineare) sono nel nucleo, `picture.rs`.
- **Ingrandire** usa `sd-cli -M upscale` (stesso archivio di `sd-server`), con
  l'avanzamento letto dalla barra dei riquadri. ×2 è ×4 seguito da una riduzione a metà:
  un modello solo, e il file ×2 non è su Hugging Face. Se la VRAM libera non basta si spegne
  `sd-server`; se la RAM non basta per l'immagine grande il lavoro si ferma con un messaggio.
- **LoRA e modelli aggiunti dall'utente.** I file scelti entrano in `models/diffusion` con un
  collegamento fisso (nessuno spazio in più) o, su un altro disco, con una copia; togliendoli
  si cancella solo quella. Un modello aggiunto è un file unico SD 1.x o SDXL, oppure la
  variante del modello di diffusione di un modello del catalogo, da cui prende encoder e VAE.
  I LoRA si scelgono con il loro peso in Crea e in Modifica.
- **Stime da tarare.** La memoria dei modelli di modifica conta il doppio dei megapixel per
  l'immagine di riferimento, e quella di Real-ESRGAN 1 GiB di lavoro: valori ragionati, non
  ancora misurati. Prova dal vivo del nucleo (Z-Image Turbo Q4, Vulkan, RTX 3060): crea
  768×512 in 21 s, zona in 12 s, allarga a 1024×640 in 19 s, ×2 in 22 s.
- **Resta per dopo**: le code parallele su più GPU (fase 1) e la prova dal vivo dei modelli
  di modifica, che vanno scaricati.
