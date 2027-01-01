// Tipi e chiamate verso il nucleo. I tipi rispecchiano quelli Rust di `app-core`.

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { locale } from "./i18n";

/** "hybrid": i primi `gpuLayers` layer in VRAM, gli altri in RAM (scelta avanzata, LO-10). */
export type Placement = "vram" | "ram" | "hybrid";

/** Stato dell'API locale avviata dall'app. */
export type ApiInfo = {
  running: boolean;
  port: number | null;
  token: string | null;
  error: string | null;
};
export type KvCacheType = "f16" | "q8_0" | "q4_0";

export type LoadParams = {
  placement: Placement;
  contextLength: number;
  kvCacheType: KvCacheType;
  threads: number | null;
  batchSize: number | null;
  loadMode: string | null;
  /** Carica anche il componente visivo (mmproj), se accanto al modello ce n'è uno. */
  vision: boolean;
  /** Solo per la collocazione ibrida: quanti layer vanno sulla GPU. */
  gpuLayers: number | null;
  /** Con `false` un modello che sa ragionare risponde subito (`--reasoning off`). */
  thinking: boolean;
  /** Permette un contesto oltre il nativo, fino al doppio, con YaRN (ADR 0030). */
  extendContext?: boolean;
  /** Usa la testa di previsione di più token, se il modello ne ha una (ADR 0037). */
  mtp?: boolean;
  /** Modello bozza per la decodifica speculativa; null = nessuno. */
  draftModel?: string | null;
  /** Adattatori LoRA accesi, con la loro forza. */
  loras?: LoraChoice[];
};

export type LoraChoice = { path: string; scale: number };

/** Un file che accompagna un modello senza esserlo (ADR 0037). */
export type SupportFile = {
  path: string;
  fileName: string;
  kind: "vision" | "mtp" | "lora";
  sizeBytes: number;
};

export type SamplingParams = {
  temperature: number;
  topP: number;
  topK: number;
  minP: number;
  repeatPenalty: number;
  seed: number | null;
  maxTokens: number | null;
  stop: string[];
};

export type Preset = {
  load: LoadParams;
  sampling: SamplingParams;
  systemPrompt: string;
};

export type ModelInfo = {
  path: string;
  fileName: string;
  name: string;
  sizeBytes: number;
  architecture: string | null;
  sizeLabel: string | null;
  quantization: string | null;
  contextLength: number | null;
  /** Numero di layer del modello (serve alla collocazione ibrida). */
  blockCount: number | null;
  /** Componente visivo nella stessa cartella: il modello può leggere le immagini. */
  mmproj: string | null;
  mmprojBytes: number | null;
  /** Testa di previsione di più token nella stessa cartella (ADR 0037). */
  mtp?: string | null;
  mtpBytes?: number | null;
  /** Adattatori LoRA della stessa architettura nella stessa cartella. */
  loras?: SupportFile[];
  /** Modelli che possono fargli da bozza: stesso vocabolario, più piccoli. */
  draftCandidates?: string[];
  /** In quanti file è diviso il modello (1 = un file solo). */
  parts: number;
  /**
   * Se e come si controlla il ragionamento ("thinking"): `switch` si accende
   * e spegne, `effort` (gpt-oss) si può solo ridurre.
   */
  thinking: "none" | "switch" | "effort";
  /**
   * Se il contesto si può estendere con YaRN: `builtIn` se il file ha già
   * un'estensione, compresa nel suo `contextLength` (ADR 0030).
   */
  contextExtension?: ContextExtension;
  /** Il contesto massimo con YaRN acceso; null se non si può estendere. */
  extendedContextLength?: number | null;
  error: string | null;
};

export type ContextExtension = "unavailable" | "available" | "builtIn";

export type LoadCheck = {
  estimate: {
    /** Pesi nella memoria scelta: con la GPU, quelli che vanno sulla GPU. */
    weightsBytes: number;
    /** Embedding d'ingresso che llama.cpp tiene sempre in RAM (0 con "Solo RAM"). */
    hostWeightsBytes: number;
    kvCacheBytes: number;
    overheadBytes: number;
    totalBytes: number;
    kvCacheKnown: boolean;
    /** Parte del totale in VRAM e in RAM ("Solo VRAM" lascia in RAM gli embedding). */
    vramBytes: number;
    ramBytes: number;
  };
  /** Memoria libera nella collocazione scelta; con quella ibrida, la VRAM. */
  availableBytes: number | null;
  /** La RAM disponibile, se la collocazione ne usa: ibrida, o "Solo VRAM" con embedding in RAM. */
  ramAvailableBytes: number | null;
  fits: boolean;
};

export type LoadedModel = {
  modelPath: string;
  modelName: string;
  params: LoadParams;
  port: number;
  pid: number;
  /** Versione di llama.cpp che lo esegue (`b12110-cuda`). */
  engine: string;
  /** Caricato con il componente visivo: legge le immagini. */
  vision: boolean;
  /** Il fattore YaRN con cui il contesto è stato esteso, se lo è. */
  yarnFactor?: number | null;
};

export type RuntimeStatus = {
  loading: boolean;
  loaded: LoadedModel | null;
  memory: {
    ramTotalBytes: number;
    ramAvailableBytes: number;
    gpu: { name: string; totalBytes: number; usedBytes: number; freeBytes: number } | null;
  };
  processRamBytes: number | null;
  processGpu: { dedicatedBytes: number; sharedBytes: number } | null;
  /** Presente se un modello in VRAM sta sconfinando in RAM (somma di tutti). */
  vramSpillBytes: number | null;
  /** Ogni modello caricato, in ordine di caricamento (ADR 0029). `loaded` è il principale. */
  models: LocalModelStatus[];
  /** "Più modelli locali insieme" è acceso. */
  multiModel: boolean;
  /** Con più modelli insieme: memoria ancora disponibile, tolto il margine per il sistema. */
  roomVramBytes: number | null;
  roomRamBytes: number | null;
};

/** Un modello locale caricato, con la sua memoria. */
export type LocalModelStatus = LoadedModel & {
  primary: boolean;
  processRamBytes: number | null;
  processGpu: { dedicatedBytes: number; sharedBytes: number } | null;
  vramSpillBytes: number | null;
};

export type Conversation = { id: number; title: string; createdAt: string; updatedAt: string };

/** Ciò che una conversazione ricorda oltre ai messaggi. */
export type ConversationSetup = {
  model: ModelRef | null;
  systemPrompt: string;
  /** Parametri solo per questa conversazione; `null` = quelli del modello. */
  sampling: SamplingParams | null;
  /** La conversazione del companion: il prompt è quello del personaggio. */
  companion?: boolean;
};

export type Message = {
  id: number;
  conversationId: number;
  role: "system" | "user" | "assistant" | "tool";
  content: string;
  model: string | null;
  createdAt: string;
  /** Token letti dal modello per questa risposta (tutta la conversazione fin lì). */
  promptTokens: number | null;
  completionTokens: number | null;
  /** Costo stimato in dollari; assente per i modelli locali o senza prezzo noto. */
  costUsd: number | null;
  /** Strumenti chiesti dal modello in questa risposta. */
  toolCalls: ToolCall[];
  /** Per un messaggio `tool`: la chiamata di cui è il risultato. */
  toolCallId: string | null;
  toolName: string | null;
  /** Per un messaggio `tool`: lo strumento è fallito o è stato negato. */
  isError: boolean;
  /** Per una risposta: l'utente l'ha interrotta a metà. */
  interrupted?: boolean;
  attachments: AttachmentInfo[];
  /** Il messaggio a cui risponde; null per il primo. */
  parentId: number | null;
  /** Le versioni di questo messaggio nei vari rami (lui compreso), dalla più vecchia; vuoto se è una sola. */
  siblings: number[];
  /** Voci della galleria create da questo strumento (create_image / edit_image, ADR 0040). */
  mediaIds?: number[];
};

export type ToolCall = { id: string; name: string; arguments: unknown };
export type AttachmentInfo = { name: string; kind: "text" | "image" };

/** Quanto chiedere prima di lasciar agire il modello. */
export type PermissionLevel = "ask" | "edits" | "all";

/** Strumenti e permessi di una conversazione o di un agente. Il terminale vale solo per gli agenti, `mcpServers` solo in chat. */
export type ToolSettings = {
  files: boolean;
  web: boolean;
  terminal: boolean;
  /** Ricerca nei documenti consultabili (RAG locale). */
  documents?: boolean;
  /** Skill da caricare quando servono (ADR 0023). */
  skills?: boolean;
  permission: PermissionLevel;
  /** Strumenti MCP con "Consenti sempre". */
  allowedTools?: string[];
  /** Solo in chat: i server MCP scelti per la conversazione (ADR 0022). */
  mcpServers?: string[];
  /** Solo in chat: la coda di riserva propria (ADR 0027); assente o null segue le Impostazioni. */
  fallbackModels?: ModelRef[] | null;
  /** Solo in chat, con i modelli locali: che cosa fare a contesto pieno (ADR 0030). */
  contextPolicy?: ContextPolicy;
  /** Memoria a lungo termine (ADR 0036); assente: accesa in chat, spenta negli agenti. */
  memory?: boolean;
};

/** Un ricordo della memoria a lungo termine (ADR 0036). `scope`: "general" o "companion:<id>". */
export type Memory = {
  id: number;
  scope: string;
  text: string;
  /** "user", "model", "summary" (dal riassunto) o "import". */
  source: string;
  createdAt: string;
  updatedAt: string;
  uses: number;
};

/** "dropOldest": il modello smette di leggere i turni più vecchi; "summarize": li riassume; "stop": si ferma. */
export type ContextPolicy = "stop" | "dropOldest" | "summarize";

/** Una skill installata (ADR 0023). `error` se il suo SKILL.md non si legge. */
export type Skill = {
  name: string;
  description: string;
  instructions: string;
  enabled: boolean;
  /** Gli altri file della skill, relativi alla sua cartella. */
  files: string[];
  path: string;
  error?: string;
};

export type SkillDraft = { name: string; description: string; instructions: string };

/** La skill importata, oppure il nome di quella già presente da sostituire. */
export type SkillImport = { installed?: Skill; existing?: string };

/** Un server MCP configurato. `id` vuoto per uno non ancora salvato. */
export type McpServer = {
  id: string;
  name: string;
  /** "stdio": programma avviato dall'app; "http": server raggiunto a un indirizzo. */
  transport: "stdio" | "http";
  command: string;
  args: string[];
  /** Coppie [nome, valore]. */
  env: [string, string][];
  url: string;
  /** Intestazioni HTTP, coppie [nome, valore] (di solito Authorization). */
  headers: [string, string][];
  /** Solo HTTP: intestazioni scritte a mano o accesso dal browser (ADR 0024). */
  auth?: "headers" | "oauth";
  /** Solo OAuth: client registrato dall'utente, per i servizi senza registrazione dinamica. */
  clientId?: string;
  clientSecret?: string;
};

/** Stato dell'accesso OAuth a un server. `expiresAt` in secondi dal 1970. */
export type OAuthStatus = { signedIn: boolean; expiresAt: number | null; refreshable: boolean };
export type OAuthStart = { url: string; host: string };

export type McpToolInfo = { name: string; description: string };

/** Un comando `/` di un plugin (ADR 0026). */
export type PluginCommand = {
  name: string;
  description: string;
  argumentHint: string;
  file: string;
  takesArguments: boolean;
};
export type PluginCommandInfo = PluginCommand & { plugin: string };

/** Un plugin installato e ciò che ha creato. */
export type PluginRecord = {
  name: string;
  version: string;
  description: string;
  author: string;
  path: string;
  skills: string[];
  mcpServers: string[];
  agents: number[];
  commands: PluginCommand[];
  /** Avvisi dell'installazione: parti saltate, valori da completare. */
  notes: string[];
};
export type PluginInstall = { installed?: PluginRecord; existing?: string };

/** Un prompt di un server MCP, offerto in chat come comando `/` (ADR 0025). */
export type McpPrompt = {
  /** Posizione del server tra quelli della conversazione. */
  server: number;
  serverName: string;
  name: string;
  description: string;
  arguments: { name: string; description: string; required: boolean }[];
  /** Il server sa suggerire i valori degli argomenti. */
  completions: boolean;
};

/** Nome leggibile di uno strumento MCP (`mcp__server__strumento`), oppure null. */
export function mcpToolLabel(name: string): string | null {
  if (!name.startsWith("mcp__")) return null;
  const [server, ...tool] = name.slice(5).split("__");
  return `MCP ${server.replace(/_/g, " ")}: ${tool.join("__")}`;
}

/** La definizione di un agente. `id` 0 per uno non ancora salvato. */
export type Agent = {
  id: number;
  name: string;
  description: string;
  instructions: string;
  model: ModelRef;
  folders: string[];
  tools: ToolSettings;
  /** Server MCP (identificatori) avviati con ogni sessione. */
  mcpServers: string[];
  maxSteps: number;
  /** Token massimi che il modello scrive in un passo. */
  maxStepTokens: number;
  /** Fotografa le cartelle prima di ogni sessione, per poter annullare tutto. */
  restorePoints: boolean;
  /** Agenti (id) a cui questo può affidare parte del lavoro. */
  delegates: number[];
  /** La coda di riserva propria (ADR 0027); assente o null segue le Impostazioni. */
  fallbackModels?: ModelRef[] | null;
};

/** Una cartella fotografata prima che l'agente lavorasse. */
export type RestorePoint = { folder: string; commit: string; files: number };

export type SessionStatus = "running" | "paused" | "waiting" | "done" | "stopped" | "failed" | "interrupted";

export type AgentSession = {
  id: number;
  agentId: number | null;
  agentName: string;
  conversationId: number;
  task: string;
  status: SessionStatus;
  /** Errore o avviso con cui la sessione si è fermata. */
  note: string | null;
  createdAt: string;
  updatedAt: string;
  /** Cartelle fotografate prima che l'agente lavorasse; vuoto se non ce ne sono. */
  restorePoints: RestorePoint[];
  /** La sessione che ha affidato questo lavoro, se l'ha avviata un altro agente. */
  parentSessionId: number | null;
  /** La pianificazione che l'ha avviata (ADR 0028). */
  scheduleId: number | null;
  /** Nessuno la sorveglia: gli strumenti da confermare si rifiutano. */
  unattended: boolean;
};

/** Quando parte un compito pianificato. Orari locali; giorni da 1 (lunedì) a 7, vuoto = tutti. */
export type Recurrence =
  | { kind: "once"; at: string }
  | { kind: "daily"; time: string; weekdays: number[] }
  | { kind: "everyHours"; hours: number; start: string; weekdays: number[] };

export type OnConflict = "wait" | "replace";
export type OnMissed = "catchUp" | "skip";
export type NotifyWhen = "always" | "problems" | "never";
export type ScheduleOutcome = "done" | "partial" | "failed" | "stopped" | "skipped";

/** Una pianificazione: un agente, un compito e quando eseguirlo (ADR 0028). */
export type Schedule = {
  id: number;
  agentId: number;
  task: string;
  recurrence: Recurrence;
  /** Il file GGUF da caricare, per gli agenti con modello locale. */
  localModel?: string;
  onConflict: OnConflict;
  onMissed: OnMissed;
  notify: NotifyWhen;
  maxMinutes: number;
  enabled: boolean;
  /** Secondi dal 1970: scritti dal nucleo. */
  nextRun?: number;
  lastRun?: number;
  lastOutcome?: ScheduleOutcome;
  lastNote?: string;
  lastSessionId?: number;
  /** In coda o al lavoro adesso. */
  running: boolean;
};

/** Ciò che una sessione al lavoro sta facendo in questo momento. */
export type LiveState = {
  status: SessionStatus | null;
  streaming: string;
  reasoning: string;
  request: ToolRequest | null;
  /** Cambia a ogni nuovo messaggio salvato. */
  revision: number;
};

/** Una voce del registro delle azioni. */
export type ActionRecord = {
  id: number;
  createdAt: string;
  conversationId: number | null;
  sessionId: number | null;
  kind: "chat" | "agent";
  source: string;
  tool: string;
  summary: string;
  approval: "auto" | "user" | "denied" | "refused" | "interrupted" | "unattended";
  isError: boolean;
  result: string;
};

/** Le sessioni che stanno ancora lavorando (o aspettano di poterlo fare). */
export const isActive = (status: SessionStatus) => status === "running" || status === "paused" || status === "waiting";

/** Risposta dell'utente a una richiesta di usare uno strumento. */
export type Approval = "deny" | "once" | "always";

export type ToolRequest = { id: string; name: string; summary: string; arguments: unknown };

/** Parametri di generazione e prompt di sistema salvati con un nome. */
export type NamedPreset = { name: string; sampling: SamplingParams; systemPrompt: string };

export type HubRepo = { id: string; downloads: number; likes: number };
export type HubPart = { path: string; sizeBytes: number; sha256: string | null };
export type HubFile = HubPart & {
  /** Le parti di un modello diviso (vuoto per un file solo). */
  parts: HubPart[];
  /**
   * `vision`: componente visivo (mmproj) che fa leggere le immagini al modello;
   * `mtp`: testa di previsione di più token; `lora`: adattatore (ADR 0037).
   */
  kind: "model" | "vision" | "mtp" | "lora";
};

export type DownloadState = {
  /** `<repo>/<file>`: più download possono procedere insieme. */
  id: string;
  repo: string;
  file: string;
  doneBytes: number;
  totalBytes: number;
  phase: "downloading" | "done" | "failed" | "cancelled";
  error: string | null;
  /** Hugging Face non ha pubblicato l'impronta: controllata solo la dimensione. */
  unverified: boolean;
};

export type Theme = "system" | "light" | "dark";

/** Preferenze generali dell'app. */
export type Preferences = {
  theme: Theme;
  /** Chiudendo la finestra il nucleo resta attivo nell'area di notifica. */
  keepRunning: boolean;
  /** Minuti senza richieste dopo cui il modello locale si scarica; 0 = mai. */
  idleUnloadMinutes: number;
  /** All'avvio chiede a GitHub se c'è una versione nuova. */
  checkUpdates: boolean;
  /** Il primo avvio guidato è concluso (o saltato). */
  onboarded: boolean;
  /** Più modelli locali caricati insieme, finché entrano in memoria (ADR 0029). */
  multiModel: boolean;
  /** Tetto in più al numero di modelli insieme; 0 = nessuno, decide la memoria. */
  maxLocalModels: number;
};

/** Protezioni accese di base, che l'utente può spegnere nelle Impostazioni. */
/** Limiti di spesa per i modelli cloud, in dollari; null = nessun limite. */
export type SpendLimits = { monthlyUsd: number | null; conversationUsd: number | null };
export type Spending = { monthUsd: number; limits: SpendLimits };

/** Documenti consultabili (RAG locale). */
export type RagSettings = { embeddingModel: string | null; folders: string[] };
export type RagStatus = {
  settings: RagSettings;
  files: number;
  chunks: number;
  indexing: boolean;
  doneFiles: number;
  totalFiles: number;
  error: string | null;
  skipped: string[];
};

export type SecuritySettings = {
  /** Conferma prima che il modello apra un indirizzo inventato mentre vede i file. */
  exfiltrationGuard: boolean;
  /** Conferma prima di aprire nel browser un collegamento di una risposta. */
  confirmLinks: boolean;
};

/** Importo in dollari: più decimali per le cifre piccole, tipiche di una singola risposta. */
export function usd(amount: number): string {
  const digits = amount >= 1 ? 2 : amount >= 0.01 ? 3 : 4;
  return `$${amount.toLocaleString(locale(), { minimumFractionDigits: digits, maximumFractionDigits: digits })}`;
}

export type GenerationStats = {
  promptTokens: number | null;
  completionTokens: number | null;
  tokensPerSecond: number | null;
  cacheReadTokens?: number | null;
  cacheWriteTokens?: number | null;
};

export type SendOutcome = {
  conversation: Conversation;
  assistantMessage: Message | null;
  stats: GenerationStats;
  cancelled: boolean;
  /** Avviso da mostrare sotto la risposta (troncata, rifiutata…). */
  notice: string | null;
};

export type ProviderKind = "anthropic" | "openai_compatible";

export type CloudModel = {
  id: string;
  name: string;
  contextLength: number | null;
  maxOutputTokens: number | null;
  /** Dollari per milione di token letti / generati, se noti. */
  inputPrice: number | null;
  outputPrice: number | null;
};

/** Dati di un provider che l'utente può modificare. */
export type Provider = {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  models: CloudModel[];
};

export type ProviderInfo = Provider & {
  hasKey: boolean;
  /** Parametri di generazione accettati da questo provider. */
  supportedParams: string[];
};

/** Il modello a cui inviare un messaggio. */
/** Senza `path`, il modello locale principale; con `path`, quel file (ADR 0029). */
export type ModelRef = { kind: "local"; path?: string } | { kind: "cloud"; providerId: string; model: string };

/** Confronta due percorsi: insensibile alle maiuscole su Windows, esatto su Linux/POSIX. */
export function samePath(a: string | null | undefined, b: string | null | undefined): boolean {
  if (!a || !b) return false;
  const win = /^[a-zA-Z]:[\\/]|^\\\\/.test(a) || /^[a-zA-Z]:[\\/]|^\\\\/.test(b);
  return win ? a.replace(/\//g, "\\").toLowerCase() === b.replace(/\//g, "\\").toLowerCase() : a === b;
}

/** Il nome di un file di modello, senza cartella né `.gguf`. */
export const modelFileName = (path: string) => (path.split(/[\\/]/).pop() ?? path).replace(/\.gguf$/i, "");

/** Chiave sotto cui sono salvati i parametri di un modello cloud. */
export function cloudPresetKey(providerId: string, model: string): string {
  return `cloud:${providerId}:${model}`;
}

export type StreamEvent =
  | { type: "text"; text: string }
  | { type: "reasoning"; text: string }
  /** Nuovi messaggi in archivio (risposta parziale, risultato di uno strumento). */
  | { type: "saved" }
  | ({ type: "toolRequest" } & ToolRequest)
  /** Il modello cloud ha dato errore: risponde un modello della coda di riserva. */
  | { type: "modelSwitch"; from: string; to: string; reason: string }
  /** Uno strumento ha creato o modificato un'immagine in galleria (ADR 0040). */
  | { type: "media"; id: number };

export type CoreInfo = { version: string; schemaVersion: number };

export type EngineVariant = "cuda" | "vulkan" | "cpu";

export type InstalledEngine = { dirName: string; variant: EngineVariant | null };

export type EngineStatus = {
  /** Versione che userà il prossimo caricamento. */
  installed: string | null;
  engines: InstalledEngine[];
  /** Variante scelta; null finché non se ne installa una. */
  selected: EngineVariant | null;
  build: string;
  recommended: EngineVariant;
  downloadBytes: number;
  variants: { variant: EngineVariant; downloadBytes: number }[];
};

/** Una build di llama.cpp più recente su GitHub (ADR 0038). */
export type EngineUpdate = {
  /** Variante in uso; null se llama.cpp non è installato. */
  variant: EngineVariant | null;
  /** Build più recente installata di quella variante. */
  current: string | null;
  /** Ultima versione stabile (`v1.1.0`) e la sua build (`b12774`). */
  version: string;
  latest: string;
  publishedAt: string | null;
  available: boolean;
  downloadBytes: number;
};

export type InstallProgress = {
  phase: "download" | "extract";
  doneBytes: number;
  totalBytes: number;
};

// ── Trascrizione (ADR 0031) ──

export type WhisperVariant = "cuda" | "cpu";
export type InstalledWhisper = { dirName: string; variant: WhisperVariant | null };

export type TranscriptionSettings = {
  /** Il modello per i file della pagina Trascrizione. */
  model: string | null;
  /** Il modello per gli audio allegati in chat; null = come per i file. */
  chatModel: string | null;
  /** Il modello per la traduzione; null = il migliore scaricato che traduce. */
  translateModel: string | null;
  /** Codice della lingua; null = riconosci da sola. */
  language: string | null;
  translate: boolean;
  device: "auto" | "cpu";
  /** Filtro VAD: le parti senza voce non vanno a Whisper. */
  vad: boolean;
  variant: WhisperVariant | null;
  extraModels: string[];
};

export type WhisperModelInfo = {
  name: string;
  catalogId: string | null;
  /** Il file, se c'è sul disco. */
  path: string | null;
  sizeBytes: number;
  engine: "whisper" | "parakeet";
  /** Sa tradurre in inglese. */
  translates: boolean;
  /** Sta nella cartella dell'app: "Elimina" cancella il file. */
  owned: boolean;
  memoryBytes: number;
};

export type TranscriptionStatus = {
  build: string;
  recommended: WhisperVariant;
  variants: { variant: WhisperVariant; downloadBytes: number }[];
  engines: InstalledWhisper[];
  /** La versione che userà la prossima trascrizione. */
  active: string | null;
  settings: TranscriptionSettings;
  models: WhisperModelInfo[];
  hasNvidia: boolean;
  /** Il modello del filtro VAD è scaricato. */
  vadReady: boolean;
  /** L'identificatore del modello del catalogo proposto per questo PC. */
  recommendedModel: string;
};

export type TranscriptionJob = {
  id: number;
  path: string;
  fileName: string;
  phase: "queued" | "running" | "done" | "failed" | "cancelled";
  doneSecs: number;
  totalSecs: number | null;
  chunk: number;
  chunks: number | null;
  gpu: boolean | null;
  language: string | null;
  /** Il modello con cui lavora. */
  modelName: string | null;
  chars: number;
  error: string | null;
  /** Il modello non entrava nella VRAM: si può riprovare sul processore. */
  retryOnCpu: boolean;
  /** Partito da un allegato in chat. */
  attachment: boolean;
};

export type TranscriptionActivity = {
  jobs: TranscriptionJob[];
  downloads: DownloadState[];
  server: { modelName: string; gpu: boolean } | null;
  installing: boolean;
  /** L'ultima installazione di whisper.cpp, in corso o finita (finché non la si toglie). */
  install: {
    variant: WhisperVariant;
    progress: InstallProgress | null;
    running: boolean;
    error: string | null;
  } | null;
};

/** Estensioni dei file audio che il nucleo sa leggere. */
export const AUDIO_EXTENSIONS = ["mp3", "m4a", "mp4", "aac", "m4b", "flac", "ogg", "oga", "wav"];

export function isAudioPath(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return !path.startsWith("trascrizione:") && !path.startsWith(STORED_PREFIX) && AUDIO_EXTENSIONS.includes(ext);
}

/** Come il nucleo indica tra gli allegati la trascrizione finita di un file audio. */
export const transcriptionRef = (id: number) => `trascrizione:${id}`;

// ── Immagini e video (ADR 0040) ─────────────────────────────────────────

export type SdVariant = "cuda" | "vulkan" | "cpu";
export type InstalledSd = { dirName: string; variant: SdVariant | null };

export type MediaSettings = {
  variant: SdVariant | null;
  /** Il dispositivo (`CUDA0`, `Vulkan1`, `CPU`…); `null` = lo sceglie il motore. */
  device: string | null;
  model: string | null;
  outputDir: string | null;
  pngMetadata: boolean;
  /** Tempi misurati sul PC, li scrive il nucleo. */
  timings: Record<string, number>;
  /** Il modello per modificare a parole, per rifare una zona, per ingrandire, per creare video. */
  editModel: string | null;
  inpaintModel: string | null;
  upscaleModel: string | null;
  videoModel?: string | null;
  videoEditModel?: string | null;
  /** Li scrive solo il nucleo (si aggiungono con `addMediaModel`/`addMediaLora`). */
  userModels: UserModel[];
  loras: UserLora[];
  cloudProviderId?: string | null;
  cloudModel?: string | null;
  cloudVideoProviderId?: string | null;
  cloudVideoModel?: string | null;
  toolProviderId?: string | null;
  toolCloudModel?: string | null;
};

export type UserModelKind = "sd1" | "sdxl" | "variant";
export type UserModel = {
  id: string;
  name: string;
  kind: UserModelKind;
  file: string;
  size: number;
  base: string | null;
};
export type UserLora = { id: string; name: string; file: string; size: number };

export type ModelUse = "createImage" | "editImage" | "inpaint" | "upscale" | "createVideo" | "editVideo";
export type EditMode =
  | "create"
  | "instruct"
  | "inpaint"
  | "outpaint"
  | "upscale"
  | "createVideo"
  | "upscaleVideo"
  | "editVideo"
  | "extendVideo";

export type VideoSourceInfo = {
  width: number;
  height: number;
  fps: number;
  frameCount: number;
  durationSecs: number;
};

export type VideoDefaults = {
  width: number;
  height: number;
  fps: number;
  defaultFrames: number;
  maxFrames: number;
  frameStep: number;
  initImage: boolean;
  endImage: boolean;
};
export type Expand = { left: number; top: number; right: number; bottom: number };
export type MediaLoraChoice = { id: string; weight: number };

export type MediaFit = "gpu" | "offload" | "tooBig" | "cpu" | "unmeasured";

export type MemoryNeed = {
  gpuBytes: number;
  tiledGpuBytes: number;
  offloadGpuBytes: number;
  offloadRamBytes: number;
};

export type MediaModelInfo = {
  id: string;
  name: string;
  quant: string;
  displayName: string;
  files: { slot?: string; file: string; repo: string; sizeBytes: number; ready: boolean; shared: boolean }[];
  ready: boolean;
  downloadBytes: number;
  missingBytes: number;
  license: string;
  licenseUrl: string;
  commercial: boolean;
  steps: number;
  cfg: number;
  /** Usa "cosa evitare". */
  negative: boolean;
  baseSide: number;
  maxMegapixels: number;
  sizeMultiple: number;
  fast: boolean;
  memory: MemoryNeed;
  /** La VRAM che userà alla misura di base (VAE intero se c'entra, se no a riquadri). */
  vramBytes: number;
  fit: MediaFit;
  secsPerStepMp: number | null;
  uses: ModelUse[];
  /** Aggiunto dall'utente: non si scarica, si toglie e basta. */
  user: boolean;
  /** Riceve l'immagine da modificare come riferimento (modelli di modifica). */
  reference: boolean;
  maskStrength: number | null;
  video?: VideoDefaults | null;
};

export type CloudMediaService = "openAi" | "google";

export type CloudMediaModel = {
  id: string;
  name: string;
};

export type CloudMediaProvider = {
  id: string;
  name: string;
  service: CloudMediaService;
  hasKey: boolean;
  models: CloudMediaModel[];
  fetched: boolean;
  videoModels?: CloudMediaModel[];
  videoFetched?: boolean;
};

export type MediaStatus = {
  build: string;
  recommendedVariant: SdVariant;
  variants: { variant: SdVariant; downloadBytes: number }[];
  engines: InstalledSd[];
  active: string | null;
  settings: MediaSettings;
  models: MediaModelInfo[];
  cloudProviders: CloudMediaProvider[];
  recommendedModel: string | null;
  /** Il modello proposto per ogni uso (`editImage`, `inpaint`, `upscale`). */
  recommendedByUse: Partial<Record<ModelUse, string>>;
  memory: { ramTotalBytes: number; gpuName: string | null; vramTotalBytes: number | null };
  outputDir: string;
  hasNvidia: boolean;
};

export type MemoryMode = "auto" | "freeGpu" | "offload";

export type ImageRequest = {
  model: string;
  prompt: string;
  negativePrompt: string;
  width: number;
  height: number;
  count: number;
  seed: number | null;
  steps: number | null;
  cfg: number | null;
  initImage: string | null;
  strength: number | null;
  memory: MemoryMode;
  mode?: EditMode;
  /** L'immagine da modificare, per i modi di "Modifica". */
  sourceImage?: string | null;
  /** La zona dipinta, PNG come `data:` URL (solo in andata: il nucleo la salva). */
  maskPng?: string | null;
  maskFile?: string | null;
  expand?: Expand;
  /** Di quanto ingrandire: 2 o 4. */
  scale?: number;
  loras?: MediaLoraChoice[];
  /** `null` = modello locale; altrimenti l'id del provider cloud scelto. */
  providerId?: string | null;
  /** Qualità per i servizi cloud (`auto`, `low`, `medium`, `high`, o `1K`/`2K`/`4K`). */
  cloudQuality?: string | null;
  /** Formato/proporzione per i servizi cloud (`auto`, `1024x1024`, `16:9`…). */
  cloudFormat?: string | null;
  /** Ultimo fotogramma facoltativo per i video. */
  endImage?: string | null;
  /** Durata richiesta per i video (secondi). */
  durationSecs?: number | null;
  /** Fotogrammi al secondo per i video locali. */
  fps?: number | null;
  /** Fotogrammi totali per i video locali. */
  videoFrames?: number | null;
  /** Video sorgente (file MP4/MOV/AVI o cartella PNG) per Video → Modifica. */
  sourceVideo?: string | null;
  /** Identificatore lato servizio di un video cloud (es. OpenAI Sora) per il remix. */
  cloudVideoId?: string | null;
};

export type MemoryChoice = {
  needBytes: number;
  freeBytes: number;
  canFreeGpu: boolean;
  offloadGpuBytes: number;
  offloadRamBytes: number;
  ramAvailableBytes: number;
};

export type MediaJob = {
  id: number;
  phase: "queued" | "running" | "done" | "failed" | "cancelled";
  request: ImageRequest;
  modelName: string;
  /** `"local"`, oppure il nome del provider cloud. */
  origin: string;
  stage: string;
  image: number;
  step: number;
  steps: number;
  elapsedSecs: number;
  estimateSecs: number | null;
  error: string | null;
  memoryChoice: MemoryChoice | null;
  results: number[];
  previewRev: number;
  offload: boolean;
  freedGpu: boolean;
  notice?: string | null;
  progressPercent?: number | null;
};

export type MediaActivity = {
  jobs: MediaJob[];
  downloads: DownloadState[];
  installing: boolean;
  install: {
    variant: SdVariant;
    build: string;
    progress: InstallProgress | null;
    running: boolean;
    error: string | null;
  } | null;
  server: { modelName: string | null; offload: boolean } | null;
};

export type SdUpdate = {
  variant: SdVariant;
  current: string | null;
  latest: string;
  publishedAt: string | null;
  available: boolean;
  downloadBytes: number;
};

export type MediaItem = {
  id: number;
  kind: string;
  path: string;
  prompt: string;
  negativePrompt: string;
  modelId: string;
  modelName: string;
  origin: string;
  seed: number | null;
  width: number;
  height: number;
  request: Partial<ImageRequest> | null;
  createdAt: string;
  exists: boolean;
};

export type SdDevice = { name: string; description: string };

/** I byte di un'immagine dal nucleo come indirizzo `blob:` (da liberare con `URL.revokeObjectURL`). */
function pngUrl(bytes: ArrayBuffer): string | null {
  if (bytes.byteLength === 0) return null;
  return URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
}

/** I byte di un video MP4 dal nucleo come indirizzo `blob:` (da liberare con `URL.revokeObjectURL`). */
function mp4Url(bytes: ArrayBuffer): string | null {
  if (bytes.byteLength === 0) return null;
  return URL.createObjectURL(new Blob([bytes], { type: "video/mp4" }));
}

/** Un allegato già salvato con un messaggio, ripreso in un ramo (nel nucleo `STORED_PREFIX`). */
const STORED_PREFIX = "allegato:";
export const storedAttachmentRef = (messageId: number, index: number, name: string) =>
  `${STORED_PREFIX}${messageId}:${index}:${name}`;

/** Il nome da mostrare di un allegato: il file, o il nome di quello ripreso da un messaggio. */
export function attachmentName(path: string): string {
  if (path.startsWith(STORED_PREFIX)) return path.split(":").slice(3).join(":");
  return path.split(/[\\/]/).pop() ?? path;
}

// ── Voce in chat (ADR 0032) ──

export type VoiceEngine = "windows" | "piper" | "custom" | "sample";
export type VoiceRef = { engine: VoiceEngine; id: string };

export type VoiceSettings = {
  /** La voce per l'italiano; `null` = la prima voce disponibile in italiano. */
  voiceIt: VoiceRef | null;
  voiceEn: VoiceRef | null;
  /** Velocità della lettura: 1 = normale (da 0,5 a 2). */
  rate: number;
  /** Microfono e altoparlante; `null` = quelli predefiniti del sistema. */
  inputDevice: string | null;
  outputDevice: string | null;
  autoSend: boolean;
  autoRead: boolean;
  /** Il tasto da tenere premuto per parlare (`F9`, `Ctrl+Space`); vuoto = nessuno. */
  shortcut: string;
  /**
   * Con che cosa si trascrive la dettatura (ADR 0035): `fast` = Parakeet in
   * memoria se è scaricato, `transcription` = il modello degli audio in chat.
   */
  dictation: "fast" | "transcription";
};

/** Il modello della dettatura (Parakeet con sherpa-onnx, ADR 0035). */
export type DictationModelInfo = {
  id: string;
  sizeBytes: number;
  license: string;
  licenseUrl: string;
  installed: boolean;
  /** È caricato in memoria adesso. */
  loaded: boolean;
  customPath?: string | null;
};

/** Il modello di clonazione vocale zero-shot (Pocket TTS con sherpa-onnx). */
export type CloningModelInfo = {
  id: string;
  sizeBytes: number;
  license: string;
  licenseUrl: string;
  installed: boolean;
  customPath?: string | null;
};

/** Un modello vocale locale caricato dall'utente (Piper/VITS, Kokoro, Matcha). */
export type UserVoiceModel = {
  id: string;
  name: string;
  language: string;
  kind: string;
  speakerId: number;
  noise: [number, number];
  path: string;
  owned: boolean;
  sizeBytes: number;
};

/** Una voce campionata dall'utente (da file audio o dal microfono). */
export type VoiceSampleInfo = {
  id: string;
  name: string;
  language: string;
  durationSecs: number;
  sizeBytes: number;
};

export type SystemVoice = { id: string; name: string; language: string; female: boolean };

export type PiperVoiceInfo = {
  id: string;
  name: string;
  language: "it" | "en";
  female: boolean;
  sizeBytes: number;
  license: string;
  licenseUrl: string;
  /** La licenza permette l'uso commerciale. */
  commercial: boolean;
  installed: boolean;
};

export type VoiceDownload = {
  /** `sherpa-onnx` o l'identificatore di una voce. */
  id: string;
  doneBytes: number;
  totalBytes: number;
  running: boolean;
  error: string | null;
};

export type AudioDevice = { id: string; name: string };

export type VoiceStatus = {
  settings: VoiceSettings;
  systemVoices: SystemVoice[];
  piperVoices: PiperVoiceInfo[];
  customVoices?: UserVoiceModel[];
  voiceSamples?: VoiceSampleInfo[];
  cloningModel?: CloningModelInfo;
  sherpaVersion: string;
  sherpaAvailable: boolean;
  sherpaInstalled: boolean;
  sherpaBytes: number;
  inputs: AudioDevice[];
  outputs: AudioDevice[];
  downloads: VoiceDownload[];
  dictationModel: DictationModelInfo;
  recording: boolean;
  sampling?: boolean;
  speaking: string | null;
};

export type VoiceEvent =
  | { type: "level"; level: number }
  | { type: "recordingLimit" }
  | { type: "speaking"; key: string | null }
  | { type: "speakError"; message: string };

// ── Sintesi vocale in file (ADR 0039) ──

export type AudioFormat = "mp3" | "wav";

/** Una voce con cui creare un file: di Windows o Piper scaricata. */
export type SpeechVoice = {
  engine: VoiceEngine;
  id: string;
  name: string;
  /** `it`, `en`… */
  language: string;
  license: string | null;
  licenseUrl: string | null;
  /** La licenza permette l'uso commerciale; `null` per le voci di Windows. */
  commercial: boolean | null;
};

export type SpeechFileRequest = {
  text: string;
  destination: string;
  format: AudioFormat;
  /** `null` = la voce delle impostazioni per la lingua del testo. */
  voice: VoiceRef | null;
  /** `it`, `en`, o `null` = dedotta dal testo. */
  language: string | null;
  rate: number;
};

export type SpeechJob = {
  id: number;
  destination: string;
  fileName: string;
  format: AudioFormat;
  phase: "queued" | "running" | "done" | "failed" | "cancelled";
  /** Frasi dette e frasi in tutto. */
  done: number;
  total: number;
  audioSecs: number;
  elapsedSecs: number;
  voiceName: string;
  language: string;
  /** Da dove arriva: la pagina, lo strumento di un modello o l'API locale. */
  source: "page" | "tool" | "api";
  sizeBytes: number | null;
  error: string | null;
};

/** Il testo più lungo che si accetta (come nel nucleo). */
export const SPEECH_MAX_CHARS = 200_000;
/** La chiave della lettura di prova della pagina (come nel nucleo). */
export const SPEECH_PREVIEW_KEY = "sintesi-anteprima";

/** L'errore del microfono negato dal sistema: l'interfaccia offre le impostazioni audio/privacy. */
export const MIC_DENIED_PREFIXES = [
  "Windows non lascia usare il microfono",
  "Il sistema non lascia usare il microfono",
];
export const isMicDeniedError = (error: string) => MIC_DENIED_PREFIXES.some((p) => error.startsWith(p));

/**
 * Segue gli eventi della voce. Restituisce la funzione che smette di seguirli;
 * fuori dall'app (nelle prove) non succede niente.
 */
export async function onVoiceEvent(handler: (event: VoiceEvent) => void): Promise<() => void> {
  try {
    return await listen<VoiceEvent>("voice", (event) => handler(event.payload));
  } catch {
    return () => {};
  }
}

export const api = {
  coreInfo: () => invoke<CoreInfo>("core_info"),

  engineStatus: () => invoke<EngineStatus>("engine_status"),

  transcriptionStatus: () => invoke<TranscriptionStatus>("transcription_status"),
  voiceStatus: () => invoke<VoiceStatus>("voice_status"),
  voiceSettings: () => invoke<VoiceSettings>("voice_settings"),
  setVoiceSettings: (settings: VoiceSettings) => invoke<void>("set_voice_settings", { settings }),
  startVoiceDownload: (id: string) => invoke<void>("start_voice_download", { id }),
  dismissVoiceDownload: (id: string) => invoke<void>("dismiss_voice_download", { id }),
  removePiperVoice: (id: string) => invoke<void>("remove_piper_voice", { id }),
  addCustomVoiceModel: (path: string, name: string, language: string, speakerId = 0) =>
    invoke<UserVoiceModel>("add_custom_voice_model", { path, name, language, speakerId }),
  removeCustomVoiceModel: (id: string) => invoke<void>("remove_custom_voice_model", { id }),
  setCustomCloningModel: (path: string | null) => invoke<void>("set_custom_cloning_model", { path }),
  setCustomDictationModel: (path: string | null) => invoke<void>("set_custom_dictation_model", { path }),
  addVoiceSampleFromFile: (path: string, name: string, language: string) =>
    invoke<VoiceSampleInfo>("add_voice_sample_from_file", { path, name, language }),
  startVoiceSample: () => invoke<void>("start_voice_sample"),
  stopVoiceSample: (name: string, language: string) => invoke<VoiceSampleInfo>("stop_voice_sample", { name, language }),
  cancelVoiceSample: () => invoke<void>("cancel_voice_sample"),
  removeVoiceSample: (id: string) => invoke<void>("remove_voice_sample", { id }),
  playVoiceSample: (id: string) => invoke<void>("play_voice_sample", { id }),
  startDictation: () => invoke<void>("start_dictation"),
  /** Spegne il microfono e restituisce il testo detto (vuoto se non si è sentito parlare). */
  stopDictation: () => invoke<string>("stop_dictation"),
  cancelDictation: () => invoke<void>("cancel_dictation"),
  /** Legge `markdown` (tutto il testo arrivato finora) con la chiave `key`; `done` = finito. */
  speak: (key: string, markdown: string, done: boolean) => invoke<void>("speak", { key, markdown, done }),
  stopReading: () => invoke<void>("stop_reading"),
  previewVoice: (voice: VoiceRef, sample: string) => invoke<void>("preview_voice", { voice, sample }),
  openMicrophonePrivacy: () => invoke<void>("open_microphone_privacy"),
  speechVoices: () => invoke<SpeechVoice[]>("speech_voices"),
  speechJobs: () => invoke<SpeechJob[]>("speech_jobs"),
  startSpeechFile: (request: SpeechFileRequest) => invoke<number>("start_speech_file", { request }),
  previewSpeechFile: (request: SpeechFileRequest) => invoke<void>("preview_speech_file", { request }),
  cancelSpeechJob: (id: number) => invoke<void>("cancel_speech_job", { id }),
  dismissSpeechJob: (id: number) => invoke<void>("dismiss_speech_job", { id }),
  readSpeechText: (path: string) => invoke<string>("read_speech_text", { path }),
  revealSpeechFile: (id: number) => invoke<void>("reveal_speech_file", { id }),
  transcriptionActivity: () => invoke<TranscriptionActivity>("transcription_activity"),
  setTranscriptionSettings: (settings: TranscriptionSettings) =>
    invoke<void>("set_transcription_settings", { settings }),
  startWhisperInstall: (variant: WhisperVariant) => invoke<void>("start_whisper_install", { variant }),
  dismissWhisperInstall: () => invoke<void>("dismiss_whisper_install"),
  removeWhisper: (dirName: string) => invoke<void>("remove_whisper", { dirName }),
  startWhisperModelDownload: (id: string) => invoke<void>("start_whisper_model_download", { id }),
  cancelWhisperDownload: (id: string) => invoke<void>("cancel_whisper_download", { id }),
  dismissWhisperDownload: (id: string) => invoke<void>("dismiss_whisper_download", { id }),
  addWhisperModel: (path: string, engine?: "whisper" | "parakeet" | null) =>
    invoke<void>("add_whisper_model", engine ? { path, engine } : { path }),
  removeWhisperModel: (path: string) => invoke<void>("remove_whisper_model", { path }),
  startTranscription: (path: string, forceCpu: boolean, attachment: boolean) =>
    invoke<number>("start_transcription", { path, forceCpu, attachment }),
  cancelTranscription: (id: number) => invoke<void>("cancel_transcription", { id }),
  dismissTranscription: (id: number) => invoke<void>("dismiss_transcription", { id }),
  transcriptionText: (id: number, srt: boolean) => invoke<string>("transcription_text", { id, srt }),
  saveTranscription: (id: number, path: string) => invoke<void>("save_transcription", { id, path }),

  mediaStatus: () => invoke<MediaStatus>("media_status"),
  mediaActivity: () => invoke<MediaActivity>("media_activity"),
  setMediaSettings: (settings: MediaSettings) => invoke<void>("set_media_settings", { settings }),
  mediaDevices: () => invoke<SdDevice[]>("media_devices"),
  refreshMediaCloudModels: (providerId: string) =>
    invoke<CloudMediaModel[]>("refresh_media_cloud_models", { providerId }),
  startSdInstall: (variant: SdVariant, latest: boolean) => invoke<void>("start_sd_install", { variant, latest }),
  dismissSdInstall: () => invoke<void>("dismiss_sd_install"),
  checkSdUpdate: (force: boolean) => invoke<SdUpdate>("check_sd_update", { force }),
  removeSd: (dirName: string) => invoke<void>("remove_sd", { dirName }),
  startMediaModelDownload: (id: string) => invoke<void>("start_media_model_download", { id }),
  cancelMediaDownload: (id: string) => invoke<void>("cancel_media_download", { id }),
  dismissMediaDownload: (id: string) => invoke<void>("dismiss_media_download", { id }),
  removeMediaModel: (id: string) => invoke<void>("remove_media_model", { id }),
  addMediaModel: (
    path: string,
    kind: UserModelKind,
    base: string | null,
    name: string,
    extraSlots?: Record<string, string>,
  ) =>
    invoke<string>(
      "add_media_model",
      extraSlots && Object.keys(extraSlots).length > 0
        ? { path, kind, base, name, extraSlots }
        : { path, kind, base, name },
    ),
  addMediaLora: (path: string, name: string) => invoke<string>("add_media_lora", { path, name }),
  removeMediaLora: (id: string) => invoke<void>("remove_media_lora", { id }),
  /** L'immagine di partenza di una modifica come `blob:` (PNG o JPEG: il browser riconosce il tipo). */
  mediaSourceImage: async (path: string) => pngUrl(await invoke<ArrayBuffer>("media_source_image", { path })),
  /** Metadati di un video scelto per Video → Modifica. */
  mediaSourceVideoInfo: (path: string) => invoke<VideoSourceInfo>("media_source_video_info", { path }),
  /** Il video sorgente come `blob:` MP4 per l'anteprima in linea (null se non MP4). */
  mediaSourceVideo: async (path: string) => mp4Url(await invoke<ArrayBuffer>("media_source_video", { path })),
  startImageJob: (request: ImageRequest) => invoke<number>("start_image_job", { request }),
  cancelMediaJob: (id: number) => invoke<void>("cancel_media_job", { id }),
  dismissMediaJob: (id: number) => invoke<void>("dismiss_media_job", { id }),
  /** L'anteprima del lavoro come `blob:` (null se non ce n'è ancora). */
  mediaJobPreview: async (id: number) => pngUrl(await invoke<ArrayBuffer>("media_job_preview", { id })),
  mediaItems: () => invoke<MediaItem[]>("media_items"),
  mediaItemImage: async (id: number) => pngUrl(await invoke<ArrayBuffer>("media_item_image", { id })),
  mediaItemVideo: async (id: number) => mp4Url(await invoke<ArrayBuffer>("media_item_image", { id })),
  mediaItemThumbnail: async (id: number) => pngUrl(await invoke<ArrayBuffer>("media_item_thumbnail", { id })),
  mediaItemPath: (id: number) => invoke<string>("media_item_path", { id }),
  revealMediaItem: (id: number) => invoke<void>("reveal_media_item", { id }),
  deleteMediaItem: (id: number) => invoke<void>("delete_media_item", { id }),
  setEngineVariant: (variant: EngineVariant) => invoke<void>("set_engine_variant", { variant }),
  removeEngine: (dirName: string) => invoke<InstalledEngine[]>("remove_engine", { dirName }),
  installEngine: (variant: EngineVariant, onProgress: (progress: InstallProgress) => void) => {
    const channel = new Channel<InstallProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("install_engine", { variant, onProgress: channel });
  },
  checkEngineUpdate: (force: boolean) => invoke<EngineUpdate>("check_engine_update", { force }),
  installEngineUpdate: (onProgress: (progress: InstallProgress) => void) => {
    const channel = new Channel<InstallProgress>();
    channel.onmessage = onProgress;
    return invoke<string>("install_engine_update", { onProgress: channel });
  },

  modelFolders: () => invoke<string[]>("model_folders"),
  setModelFolders: (folders: string[]) => invoke<void>("set_model_folders", { folders }),
  listModels: () => invoke<ModelInfo[]>("list_models"),
  orphanSupportFiles: () => invoke<SupportFile[]>("orphan_support_files"),
  getPreset: (modelPath: string) => invoke<Preset>("get_preset", { modelPath }),
  savePreset: (modelPath: string, preset: Preset) =>
    invoke<void>("save_preset", { modelPath, preset }),
  checkLoad: (modelPath: string, params: LoadParams) =>
    invoke<LoadCheck>("check_load", { modelPath, params }),
  /** Con `replace`, scarica prima gli altri modelli anche se ne possono stare più insieme. */
  loadModel: (modelPath: string, params: LoadParams, force: boolean, replace = false) =>
    invoke<LoadedModel>("load_model", { modelPath, params, force, replace }),
  /** Scarica un modello, o tutti senza percorso. */
  unloadModel: (modelPath?: string) => invoke<void>("unload_model", { modelPath: modelPath ?? null }),
  setPrimaryModel: (modelPath: string) => invoke<void>("set_primary_model", { modelPath }),
  runtimeStatus: () => invoke<RuntimeStatus>("runtime_status"),

  listConversations: (query = "") => invoke<Conversation[]>("list_conversations", { query }),
  createConversation: () => invoke<Conversation>("create_conversation"),
  /** Non compare nella cronologia finché non la si salva con `keepConversation`. */
  createTemporaryConversation: () => invoke<Conversation>("create_temporary_conversation"),
  keepConversation: (id: number) => invoke<void>("keep_conversation", { id }),
  renameConversation: (id: number, title: string) =>
    invoke<void>("rename_conversation", { id, title }),
  deleteConversation: (id: number) => invoke<void>("delete_conversation", { id }),
  getMessages: (conversationId: number) => invoke<Message[]>("get_messages", { conversationId }),

  sendMessage: (
    conversationId: number,
    text: string,
    attachments: string[],
    sampling: SamplingParams,
    systemPrompt: string,
    model: ModelRef,
    onEvent: (event: StreamEvent) => void,
  ) => {
    const channel = new Channel<StreamEvent>();
    channel.onmessage = onEvent;
    return invoke<SendOutcome>("send_message", {
      conversationId,
      text,
      attachments,
      sampling,
      systemPrompt,
      model,
      onEvent: channel,
    });
  },
  /** Modifica (con `text`) o ripete un tuo messaggio e rigenera la risposta; ciò che seguiva resta in un altro ramo. */
  resendMessage: (
    conversationId: number,
    messageId: number,
    text: string | null,
    sampling: SamplingParams,
    systemPrompt: string,
    model: ModelRef,
    onEvent: (event: StreamEvent) => void,
  ) => {
    const channel = new Channel<StreamEvent>();
    channel.onmessage = onEvent;
    return invoke<SendOutcome>("resend_message", {
      conversationId,
      messageId,
      text,
      sampling,
      systemPrompt,
      model,
      onEvent: channel,
    });
  },
  /** Una chat nuova con i messaggi fino a `messageId` compreso e le stesse impostazioni. */
  forkConversation: (conversationId: number, messageId: number, title: string) =>
    invoke<Conversation>("fork_conversation", { conversationId, messageId, title }),
  /** Mostra il ramo della conversazione che passa per `messageId`. */
  switchBranch: (conversationId: number, messageId: number) =>
    invoke<void>("switch_branch", { conversationId, messageId }),
  /** In Markdown il ramo che si vede, in JSON (estensione .json) tutti i rami. */
  exportConversation: (conversationId: number, path: string, lang: string) =>
    invoke<void>("export_conversation", { conversationId, path, lang }),
  stopGeneration: (conversationId: number | null = null) => invoke<void>("stop_generation", { conversationId }),
  apiInfo: () => invoke<ApiInfo>("api_info"),
  regenerateApiToken: () => invoke<string>("regenerate_api_token"),
  answerToolRequest: (id: string, approval: Approval) => invoke<void>("answer_tool_request", { id, approval }),

  grantedFolders: () => invoke<string[]>("granted_folders"),
  setGrantedFolders: (folders: string[]) => invoke<void>("set_granted_folders", { folders }),
  toolDefaults: () => invoke<ToolSettings>("tool_defaults"),
  setToolDefaults: (settings: ToolSettings) => invoke<void>("set_tool_defaults", { settings }),
  conversationTools: (conversationId: number) => invoke<ToolSettings>("conversation_tools", { conversationId }),
  conversationSetup: (conversationId: number) => invoke<ConversationSetup>("conversation_setup", { conversationId }),
  setConversationModel: (conversationId: number, model: ModelRef) =>
    invoke<void>("set_conversation_model", { conversationId, model }),
  setConversationSystemPrompt: (conversationId: number, prompt: string) =>
    invoke<void>("set_conversation_system_prompt", { conversationId, prompt }),
  /** Parametri solo per questa conversazione; `null` torna a quelli del modello. */
  setConversationSampling: (conversationId: number, sampling: SamplingParams | null) =>
    invoke<void>("set_conversation_sampling", { conversationId, sampling }),
  setConversationTools: (conversationId: number, settings: ToolSettings) =>
    invoke<void>("set_conversation_tools", { conversationId, settings }),

  listActions: (limit: number, sessionId: number | null = null) =>
    invoke<ActionRecord[]>("list_actions", { limit, sessionId }),
  /** Per quanti giorni si tengono le voci del registro; 0 = per sempre. */
  actionLogDays: () => invoke<number>("action_log_days"),
  /** Restituisce quante voci troppo vecchie sono state eliminate. */
  setActionLogDays: (days: number) => invoke<number>("set_action_log_days", { days }),
  clearActions: () => invoke<number>("clear_actions"),

  listMcpServers: () => invoke<McpServer[]>("list_mcp_servers"),
  saveMcpServer: (server: McpServer) => invoke<McpServer>("save_mcp_server", { server }),
  deleteMcpServer: (id: string) => invoke<void>("delete_mcp_server", { id }),
  probeMcpServer: (server: McpServer) => invoke<McpToolInfo[]>("probe_mcp_server", { server }),
  listPlugins: () => invoke<PluginRecord[]>("list_plugins"),
  importPlugin: (path: string, replace: boolean) => invoke<PluginInstall>("import_plugin", { path, replace }),
  uninstallPlugin: (name: string) => invoke<void>("uninstall_plugin", { name }),
  pluginCommands: () => invoke<PluginCommandInfo[]>("plugin_commands"),
  pluginCommandText: (plugin: string, name: string, args: string) =>
    invoke<string>("plugin_command_text", { plugin, name, arguments: args }),
  conversationPrompts: (conversationId: number) => invoke<McpPrompt[]>("conversation_prompts", { conversationId }),
  conversationPrompt: (conversationId: number, server: number, name: string, args: Record<string, string>) =>
    invoke<string>("conversation_prompt", { conversationId, server, name, arguments: args }),
  conversationPromptCompletion: (
    conversationId: number,
    server: number,
    name: string,
    argument: string,
    value: string,
    context: Record<string, string>,
  ) =>
    invoke<string[]>("conversation_prompt_completion", { conversationId, server, name, argument, value, context }),
  mcpOauthStart: (id: string) => invoke<OAuthStart>("mcp_oauth_start", { id }),
  mcpOauthFinish: (id: string) => invoke<OAuthStatus>("mcp_oauth_finish", { id }),
  mcpOauthCancel: (id: string) => invoke<void>("mcp_oauth_cancel", { id }),
  mcpOauthStatus: (id: string) => invoke<OAuthStatus>("mcp_oauth_status", { id }),
  mcpOauthLogout: (id: string) => invoke<void>("mcp_oauth_logout", { id }),

  listSkills: () => invoke<Skill[]>("list_skills"),
  importSkill: (path: string, replace: boolean) => invoke<SkillImport>("import_skill", { path, replace }),
  saveSkill: (draft: SkillDraft, original: string | null) => invoke<Skill>("save_skill", { draft, original }),
  setSkillEnabled: (name: string, enabled: boolean) => invoke<void>("set_skill_enabled", { name, enabled }),
  deleteSkill: (name: string) => invoke<void>("delete_skill", { name }),

  listAgents: () => invoke<Agent[]>("list_agents"),
  saveAgent: (agent: Agent) => invoke<Agent>("save_agent", { agent }),
  duplicateAgent: (id: number) => invoke<Agent>("duplicate_agent", { id }),
  deleteAgent: (id: number) => invoke<void>("delete_agent", { id }),
  startAgentSession: (agentId: number, task: string) =>
    invoke<AgentSession>("start_agent_session", { agentId, task }),
  replyAgentSession: (id: number, text: string) => invoke<AgentSession>("reply_agent_session", { id, text }),
  listAgentSessions: () => invoke<AgentSession[]>("list_agent_sessions"),
  getAgentSession: (id: number) => invoke<AgentSession>("get_agent_session", { id }),
  agentSessionLive: (id: number) => invoke<LiveState | null>("agent_session_live", { id }),
  pauseAgentSession: (id: number) => invoke<void>("pause_agent_session", { id }),
  resumeAgentSession: (id: number) => invoke<void>("resume_agent_session", { id }),
  stopAgentSession: (id: number) => invoke<void>("stop_agent_session", { id }),
  deleteAgentSession: (id: number) => invoke<void>("delete_agent_session", { id }),
  /** Riporta le cartelle dell'agente a prima della sessione (si può ripetere per annullare). */
  restoreAgentSession: (id: number) => invoke<AgentSession>("restore_agent_session", { id }),
  listSchedules: () => invoke<Schedule[]>("list_schedules"),
  saveSchedule: (schedule: Schedule) => invoke<Schedule>("save_schedule", { schedule }),
  deleteSchedule: (id: number) => invoke<void>("delete_schedule", { id }),
  /** Esegue subito il compito, con le regole di un'esecuzione pianificata. */
  runScheduleNow: (id: number) => invoke<void>("run_schedule_now", { id }),
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  setAutostart: (enabled: boolean) => invoke<void>("set_autostart", { enabled }),
  restorePointsAvailable: () => invoke<boolean>("restore_points_available"),

  listNamedPresets: () => invoke<NamedPreset[]>("list_named_presets"),
  saveNamedPreset: (preset: NamedPreset) => invoke<NamedPreset>("save_named_preset", { preset }),
  deleteNamedPreset: (name: string) => invoke<void>("delete_named_preset", { name }),
  exportNamedPreset: (name: string, path: string) => invoke<void>("export_named_preset", { name, path }),
  importNamedPreset: (path: string) => invoke<NamedPreset>("import_named_preset", { path }),

  searchHub: (query: string) => invoke<HubRepo[]>("search_hub", { query }),
  hubFiles: (repo: string) => invoke<HubFile[]>("hub_files", { repo }),
  startModelDownload: (repo: string, file: HubFile, folder: string) =>
    invoke<void>("start_model_download", { repo, file, folder }),
  listDownloads: () => invoke<DownloadState[]>("list_downloads"),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  dismissDownload: (id: string) => invoke<void>("dismiss_download", { id }),

  listProviders: () => invoke<ProviderInfo[]>("list_providers"),
  /** `apiKey` vuota lascia invariata la chiave già salvata. */
  saveProvider: (provider: Provider, apiKey: string) =>
    invoke<ProviderInfo>("save_provider", { provider, apiKey: apiKey || null }),
  deleteProvider: (id: string) => invoke<void>("delete_provider", { id }),
  refreshProviderModels: (id: string) => invoke<ProviderInfo>("refresh_provider_models", { id }),

  /** La lingua scelta dall'utente; `null` finché non ne sceglie una. */
  language: () => invoke<string | null>("language"),
  setLanguage: (language: string) => invoke<void>("set_language", { language }),
  preferences: () => invoke<Preferences>("preferences"),
  setPreferences: (preferences: Preferences) => invoke<void>("set_preferences", { preferences }),
  /** `true` se chiudendo la finestra il nucleo resta nell'area di notifica. */
  runsInTray: () => invoke<boolean>("runs_in_tray"),
  securitySettings: () => invoke<SecuritySettings>("security_settings"),
  setSecuritySettings: (settings: SecuritySettings) => invoke<void>("set_security_settings", { settings }),
  spending: () => invoke<Spending>("spending"),
  ragStatus: () => invoke<RagStatus>("rag_status"),
  setRagSettings: (settings: RagSettings) => invoke<void>("set_rag_settings", { settings }),
  /** Avvia l'indicizzazione in sottofondo; l'avanzamento si legge con `ragStatus`. */
  indexDocuments: () => invoke<void>("index_documents"),
  /** Brani trovati: [file, testo, somiglianza]. */
  listMemories: (scope: string) => invoke<Memory[]>("list_memories", { scope }),
  addMemory: (scope: string, content: string) => invoke<Memory>("add_memory", { scope, content }),
  updateMemory: (id: number, content: string) => invoke<Memory>("update_memory", { id, content }),
  deleteMemory: (id: number) => invoke<void>("delete_memory", { id }),
  clearMemories: (scope: string) => invoke<number>("clear_memories", { scope }),
  searchDocuments: (query: string) => invoke<[string, string, number][]>("search_documents", { query }),
  setSpendLimits: (limits: SpendLimits) => invoke<void>("set_spend_limits", { limits }),
  fallbackModels: () => invoke<ModelRef[]>("fallback_models"),
  setFallbackModels: (models: ModelRef[]) => invoke<void>("set_fallback_models", { models }),
  /** Apre un indirizzo web nel browser di sistema. */
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  createBackup: (path: string) => invoke<BackupInfo>("create_backup", { path }),
  restoreBackup: (path: string) => invoke<void>("restore_backup", { path }),
  diagnostics: () => invoke<string>("diagnostics"),
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  checkUpdate: () => invoke<UpdateInfo | null>("check_update"),
  installUpdate: (onProgress: (progress: UpdateProgress) => void) => {
    const channel = new Channel<UpdateProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("install_update", { onProgress: channel });
  },
};

/** Una versione nuova dell'app. */
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** Note di rilascio, in Markdown. */
  notes: string | null;
  date: string | null;
  /** `true` se l'app può installare l'aggiornamento da sola (NSIS su Windows, AppImage su Linux). */
  installable: boolean;
  packageKind?: "nsis" | "portable" | "appimage" | "system";
}

export interface UpdateProgress {
  doneBytes: number;
  totalBytes: number | null;
}

/** Che cosa contiene un backup dei dati. */
export interface BackupInfo {
  appVersion: string;
  schema: number;
  created: string;
}


/** Dimensione leggibile: megabyte sotto il gigabyte, gigabyte sopra. */
export function size(bytes: number): string {
  return bytes < GIB ? `${Math.round(bytes / 1024 ** 2)} MB` : `${gb(bytes)} GB`;
}

const GIB = 1024 ** 3;

/** Byte in gigabyte con una cifra decimale, nel formato della lingua scelta. */
export function gb(bytes: number): string {
  return (bytes / GIB).toLocaleString(locale(), {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}
