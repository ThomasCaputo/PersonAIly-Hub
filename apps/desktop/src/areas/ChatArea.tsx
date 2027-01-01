import { useCallback, useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AUDIO_EXTENSIONS,
  isMicDeniedError,
  api,
  attachmentName,
  isAudioPath,
  storedAttachmentRef,
  mcpToolLabel,
  onVoiceEvent,
  samePath,
  usd,
  type Approval,
  type Conversation,
  modelFileName,
  type GenerationStats,
  type LoadedModel,
  type Message,
  type ModelInfo,
  type ModelRef,
  type Preset,
  type SamplingParams,
  type ProviderInfo,
  type RuntimeStatus,
  type SendOutcome,
  type StreamEvent,
  type ToolCall,
  type ToolRequest,
  type ToolSettings,
  type VoiceSettings,
} from "../api";
import { Markdown } from "../components/Markdown";
import { MessageActions } from "../components/MessageActions";
import { ParamsPanel } from "../components/ParamsPanel";
import { ToolRequestCard, ToolsBar } from "../components/ToolsBar";
import { PromptMenu, type PromptMenuHandle } from "../components/PromptMenu";
import { audioLabel, useAudioAttachments } from "../components/AudioAttachments";
import { MicButton } from "../components/MicButton";
import { InfoTip } from "../components/InfoTip";
import { currentLanguage, msg, num, t, tc, tcTool } from "../i18n";
import logoUrl from "../assets/logo.svg";

const attachmentFilters = () => [
  {
    name: t("Testo, PDF, immagini e audio"),
    extensions: ["txt", "md", "csv", "json", "pdf", "png", "jpg", "jpeg", "gif", "webp", ...AUDIO_EXTENSIONS],
  },
  { name: t("Tutti i file"), extensions: ["*"] },
];

/**
 * Ogni quanto si mostra il testo in arrivo. Ridisegnare il Markdown (con
 * formule e codice evidenziato) a ogni token rende l'interfaccia lenta con le
 * risposte lunghe: il lavoro cresce con il quadrato della lunghezza.
 */
const STREAM_FLUSH_MS = 60;
/** Ogni quanto, al massimo, si manda al nucleo il testo da leggere mentre arriva. */
const READ_FLUSH_MS = 250;
/** Il prompt di sistema si salva quando l'utente smette di scrivere. */
const PROMPT_SAVE_DELAY_MS = 500;

/** Nome del file da un percorso di Windows o di altri sistemi. */

/** Un titolo trasformato in un nome di file accettato da Windows. */
const safeFileName = (title: string) =>
  title.replace(/[\\/:*?"<>|]+/g, " ").replace(/\s+/g, " ").trim().slice(0, 80) || "conversazione";

/** Richiesta arrivata da fuori (la tavolozza dei comandi); `nonce` la rende nuova anche se uguale. */
export type ChatRequest = { type: "new" } | { type: "open"; id: number } | { type: "export" };
export type ChatCommand = ChatRequest & { nonce: number };

type Props = {
  /** La pagina si vede: nascosta resta montata, ma non prende file né scorciatoie. */
  active?: boolean;
  command?: ChatCommand | null;
  status: RuntimeStatus | null;
  providers: ProviderInfo[];
  activeModel: ModelRef;
  onModelChange: (model: ModelRef) => void;
  preset: Preset | null;
  onPresetChange: (preset: Preset) => void;
  onOpenModels: () => void;
  onOpenSettings: () => void;
};

/** Messaggio mostrato a schermo: salvato, oppure in arrivo dal modello. */
/** Testo e allegati non ancora inviati di una conversazione. */
type Draft = { text: string; attachments: string[] };

type Shown = { key: string; role: string; content: string; model?: string | null; saved?: Message };

export function ChatArea({
  active = true,
  command,
  status,
  providers,
  activeModel,
  onModelChange,
  preset,
  onPresetChange,
  onOpenModels,
  onOpenSettings,
}: Props) {
  const [toolSettings, setToolSettings] = useState<ToolSettings | null>(null);
  const [folderCount, setFolderCount] = useState(0);
  const [attachments, setAttachments] = useState<string[]>([]);
  const attachmentsRef = useRef<string[]>([]);
  attachmentsRef.current = attachments;
  // I file audio si trascrivono appena allegati (ADR 0031).
  const audio = useAudioAttachments((e) => setError(e));
  const addAttachments = useCallback(
    async (paths: string[]) => {
      const fresh = paths.filter((p) => !attachmentsRef.current.includes(p));
      const kept = await audio.add(fresh);
      setAttachments((current) => [...current, ...kept.filter((p) => !current.includes(p))]);
    },
    [audio.add],
  );
  const addAttachmentsRef = useRef(addAttachments);
  addAttachmentsRef.current = addAttachments;
  const [toolRequest, setToolRequest] = useState<ToolRequest | null>(null);
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [activeId, setActiveId] = useState<number | null>(null);
  const activeIdRef = useRef<number | null>(null);
  activeIdRef.current = activeId;
  const [generatingId, setGeneratingId] = useState<number | null>(null);

  // La bozza (testo e allegati) è di ogni conversazione: cambiando chat si
  // mette da parte e si ritrova tornando. `null` è la conversazione nuova.
  const drafts = useRef(new Map<number | null, Draft>());
  const draftOwner = useRef<number | null>(null);
  // La bozza con cui si apre la prossima conversazione (un ramo da un tuo messaggio).
  const incomingDraft = useRef<{ id: number; draft: Draft } | null>(null);
  /** Ferma la trascrizione degli audio che nessuna bozza tiene più. */
  const releaseAudio = (paths: string[]) => {
    const held = new Set([...attachmentsRef.current, ...[...drafts.current.values()].flatMap((d) => d.attachments)]);
    for (const path of paths) if (!held.has(path)) audio.remove(path);
  };
  const removeAttachment = (path: string) => {
    attachmentsRef.current = attachmentsRef.current.filter((p) => p !== path);
    releaseAudio([path]);
    setAttachments((current) => current.filter((p) => p !== path));
  };
  const [messages, setMessages] = useState<Message[]>([]);
  const [pendingUser, setPendingUser] = useState<string | null>(null);
  const [streaming, setStreaming] = useState<string | null>(null);
  const [reasoning, setReasoning] = useState("");
  const [stats, setStats] = useState<GenerationStats | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Il modello scelto non ha risposto e ha risposto uno della coda di riserva.
  const [switches, setSwitches] = useState<{ from: string; to: string; reason: string }[]>([]);
  const [draft, setDraft] = useState("");
  // Prompt di sistema della conversazione aperta (vuoto per una nuova).
  const [systemPrompt, setSystemPrompt] = useState("");
  // È la conversazione del companion: il prompt lo dà il suo personaggio.
  const [companionChat, setCompanionChat] = useState(false);
  const promptSaveTimer = useRef<number | undefined>(undefined);
  // Parametri solo per questa conversazione; `null` = quelli del modello (il preset).
  const [chatSampling, setChatSampling] = useState<SamplingParams | null>(null);
  const samplingSaveTimer = useRef<number | undefined>(undefined);
  const promptMenu = useRef<PromptMenuHandle>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [renaming, setRenaming] = useState<{ id: number; title: string } | null>(null);
  // Un tuo messaggio in modifica: si rimanda e la risposta si rigenera (CH-8).
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const [exported, setExported] = useState<string | null>(null);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  // File trascinati sopra la finestra, non ancora lasciati.
  const [dragging, setDragging] = useState(false);
  // Voce (ADR 0032): le impostazioni, la lettura in corso e il messaggio detto a voce.
  const [voice, setVoice] = useState<VoiceSettings | null>(null);
  const [speakingKey, setSpeakingKey] = useState<string | null>(null);
  const spoken = useRef(false);
  const draftRef = useRef("");
  draftRef.current = draft;

  useEffect(() => {
    if (draftOwner.current === activeId) return;
    const leaving = { text: draftRef.current, attachments: attachmentsRef.current };
    if (leaving.text.trim() || leaving.attachments.length > 0) drafts.current.set(draftOwner.current, leaving);
    else drafts.current.delete(draftOwner.current);
    const incoming = incomingDraft.current;
    incomingDraft.current = null;
    const next = incoming && incoming.id === activeId ? incoming.draft : drafts.current.get(activeId);
    drafts.current.delete(activeId);
    draftOwner.current = activeId;
    setDraft(next?.text ?? "");
    setAttachments(next?.attachments ?? []);
  }, [activeId]);
  // La risposta che si legge mentre arriva: il testo ricevuto finora e le
  // chiamate al nucleo, una dopo l'altra (una vecchia non deve superare quella finale).
  const reading = useRef<{ key: string; text: string; timer: number | null; chain: Promise<void> } | null>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  // Si possono allegare file (letto dal gestore del trascinamento).
  const canSendRef = useRef(false);
  const activeRef = useRef(active);
  activeRef.current = active;
  // Testo e ragionamento arrivati ma non ancora mostrati (vedi STREAM_FLUSH_MS).
  const streamBuffer = useRef({ text: "", reasoning: "", timer: null as number | null });

  const flushStream = useCallback(() => {
    const buffer = streamBuffer.current;
    if (buffer.timer !== null) window.clearTimeout(buffer.timer);
    buffer.timer = null;
    const { text, reasoning: thought } = buffer;
    buffer.text = "";
    buffer.reasoning = "";
    if (text) setStreaming((s) => (s ?? "") + text);
    if (thought) setReasoning((r) => r + thought);
  }, []);

  /** Butta il testo in attesa: è già nell'archivio, o la risposta è finita. */
  const discardStream = useCallback(() => {
    const buffer = streamBuffer.current;
    if (buffer.timer !== null) window.clearTimeout(buffer.timer);
    buffer.timer = null;
    buffer.text = "";
    buffer.reasoning = "";
  }, []);

  const queueStream = useCallback(
    (kind: "text" | "reasoning", piece: string) => {
      const buffer = streamBuffer.current;
      buffer[kind] += piece;
      if (buffer.timer === null) buffer.timer = window.setTimeout(flushStream, STREAM_FLUSH_MS);
    },
    [flushStream],
  );

  useEffect(() => discardStream, [discardStream]);

  const generating = generatingId !== null;
  const primary = status?.loaded ?? null;
  // Il modello locale scelto: uno per nome (più modelli insieme, ADR 0029) o il principale.
  const localPath = activeModel.kind === "local" ? activeModel.path : undefined;
  const loaded = !localPath
    ? primary
    : (status?.models.find((m) => samePath(m.modelPath, localPath)) ??
      (primary && samePath(primary.modelPath, localPath) ? primary : null));
  // Con un solo modello caricato la scelta per nome è "il principale".
  const pickerModel: ModelRef =
    localPath && (status?.models.length ?? 0) < 2 && primary && samePath(primary.modelPath, localPath)
      ? { kind: "local" }
      : activeModel;

  // Il modello scelto: quello locale caricato oppure uno di un provider cloud.
  const provider = activeModel.kind === "cloud" ? providers.find((p) => p.id === activeModel.providerId) : undefined;
  const cloudModel = activeModel.kind === "cloud" ? provider?.models.find((m) => m.id === activeModel.model) : undefined;
  const isCloud = activeModel.kind === "cloud";
  const modelName = isCloud ? (cloudModel?.name ?? activeModel.model) : (loaded?.modelName ?? null);
  const canSend = isCloud ? Boolean(provider?.hasKey) : loaded !== null;
  canSendRef.current = canSend && !generating;
  const contextTotal = isCloud ? (cloudModel?.contextLength ?? null) : (loaded?.params.contextLength ?? null);
  const blockedReason = isCloud
    ? !provider
      ? t("Il provider di questo modello non esiste più: scegline un altro.")
      : !provider.hasKey
        ? t("Manca la chiave API di {name}.", { name: provider.name })
        : null
    : loaded
      ? null
      : localPath
        ? t("{model} non è caricato: caricalo da Modelli o scegli un altro modello.", { model: modelFileName(localPath) })
        : t("Nessun modello locale caricato.");

  /** Manda al nucleo il testo da leggere arrivato finora; `done` = la risposta è finita. */
  const flushReading = (done: boolean) => {
    const current = reading.current;
    if (!current) return;
    if (current.timer !== null) window.clearTimeout(current.timer);
    current.timer = null;
    if (done) reading.current = null;
    if (!current.text.trim()) return;
    const text = current.text;
    current.chain = current.chain
      .then(() => api.speak(current.key, text, done))
      .catch((e) => {
        if (reading.current === current) reading.current = null;
        setError(String(e));
      });
  };

  const pushReading = (piece: string) => {
    const current = reading.current;
    if (!current) return;
    current.text += piece;
    if (current.timer === null) current.timer = window.setTimeout(() => flushReading(false), READ_FLUSH_MS);
  };

  useEffect(() => {
    api.voiceSettings().then(setVoice).catch(() => {});
    let stop: (() => void) | null = null;
    let gone = false;
    onVoiceEvent((event) => {
      if (event.type === "speaking") setSpeakingKey(event.key);
      if (event.type === "speakError") setError(event.message);
    }).then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
      const current = reading.current;
      if (current?.timer != null) window.clearTimeout(current.timer);
    };
  }, []);

  // Cambiando conversazione la lettura si ferma (non quando si apre la prima).
  const shownConversation = useRef<number | null>(null);
  useEffect(() => {
    if (shownConversation.current !== null && shownConversation.current !== activeId) {
      reading.current = null;
      api.stopReading().catch(() => {});
    }
    shownConversation.current = activeId;
  }, [activeId]);

  /** Il testo detto al microfono va nella casella, o parte subito se l'utente l'ha scelto. */
  const dictated = (text: string) => {
    const current = draftRef.current.trim();
    const next = current ? `${current} ${text}` : text;
    spoken.current = true;
    if (voice?.autoSend) {
      send(next);
      return;
    }
    setDraft(next);
  };

  const readMessage = (key: string, text: string) => {
    if (speakingKey === key) {
      api.stopReading().catch(() => {});
      return;
    }
    api.speak(key, text, true).catch((e) => setError(String(e)));
  };

  const refreshConversations = useCallback(async () => {
    const list = await api.listConversations(query);
    setConversations(list);
    return list;
  }, [query]);

  // Tornando sulla pagina si rileggono le cose che si cambiano altrove:
  // l'elenco (un confronto salvato), le impostazioni della voce e degli
  // strumenti, i server MCP e i comandi dei plugin. Il testo scritto e gli
  // allegati invece restano.
  const [visit, setVisit] = useState(0);
  const wasActive = useRef(active);
  useEffect(() => {
    if (active && !wasActive.current) {
      refreshConversations().catch(() => {});
      setVisit((v) => v + 1);
    }
    wasActive.current = active;
  }, [active, refreshConversations]);
  useEffect(() => {
    if (visit > 0) api.voiceSettings().then(setVoice).catch(() => {});
  }, [visit]);

  const commitRename = async () => {
    if (!renaming) return;
    const title = renaming.title.trim();
    setRenaming(null);
    if (title) {
      await api.renameConversation(renaming.id, title).catch((e) => setError(String(e)));
      refreshConversations().catch(() => {});
    }
  };

  useEffect(() => {
    refreshConversations()
      .then((list) => setActiveId((current) => current ?? list[0]?.id ?? null))
      .catch((e) => setError(String(e)));
  }, [refreshConversations]);

  useEffect(() => {
    setStats(null);
    setNotice(null);
    setSwitches([]);
    setEditing(null);
    setExported(null);
    if (generatingId !== null && activeId !== generatingId) {
      discardStream();
      setPendingUser(null);
      setStreaming(null);
      setReasoning("");
    }
    if (activeId === null) {
      setMessages([]);
      return;
    }
    api.getMessages(activeId).then(setMessages).catch((e) => setError(String(e)));
  }, [activeId, generatingId, discardStream]);

  // Modello e prompt di sistema della conversazione aperta: si ritrovano
  // com'erano. Una conversazione nuova parte senza prompt e con il modello in uso.
  useEffect(() => {
    setCompanionChat(false);
    if (activeId === null) {
      setSystemPrompt("");
      setChatSampling(null);
      return;
    }
    let current = true;
    api
      .conversationSetup(activeId)
      .then((setup) => {
        if (!current) return;
        setSystemPrompt(setup.systemPrompt);
        setCompanionChat(setup.companion === true);
        setChatSampling(setup.sampling ?? null);
        if (setup.model) onModelChange(setup.model);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
    // onModelChange è stabile (useCallback in App): conta solo la conversazione.
  }, [activeId]);

  /** Il modello scelto vale per la conversazione aperta e si salva con lei. */
  const chooseModel = (model: ModelRef) => {
    onModelChange(model);
    if (activeId !== null) api.setConversationModel(activeId, model).catch(() => {});
  };

  /** Il prompt vale subito; il salvataggio aspetta che l'utente smetta di scrivere. */
  const changeSystemPrompt = (prompt: string) => {
    setSystemPrompt(prompt);
    window.clearTimeout(promptSaveTimer.current);
    if (activeId === null) return;
    const id = activeId;
    promptSaveTimer.current = window.setTimeout(() => {
      api.setConversationSystemPrompt(id, prompt).catch(() => {});
    }, PROMPT_SAVE_DELAY_MS);
  };

  /** I parametri propri della chat valgono subito; si salvano quando smetti di muoverli. */
  const changeChatSampling = (sampling: SamplingParams) => {
    setChatSampling(sampling);
    window.clearTimeout(samplingSaveTimer.current);
    if (activeId === null) return;
    const id = activeId;
    samplingSaveTimer.current = window.setTimeout(() => {
      api.setConversationSampling(id, sampling).catch((e) => setError(String(e)));
    }, PROMPT_SAVE_DELAY_MS);
  };

  /** «Solo per questa chat»: parte dai parametri del modello; spenta, tornano quelli. */
  const toggleChatSampling = (own: boolean) => {
    if (!preset) return;
    const next = own ? { ...preset.sampling, stop: [...preset.sampling.stop] } : null;
    setChatSampling(next);
    window.clearTimeout(samplingSaveTimer.current);
    if (activeId !== null) api.setConversationSampling(activeId, next).catch((e) => setError(String(e)));
  };

  /** I parametri con cui rispondere: quelli della chat, se li ha, o quelli del modello. */
  const sampling = chatSampling ?? preset?.sampling ?? null;

  /** Crea la conversazione e le lascia modello, prompt e parametri scelti prima di aprirla. */
  const createConversation = async () => {
    const id = (await api.createConversation()).id;
    window.clearTimeout(promptSaveTimer.current);
    window.clearTimeout(samplingSaveTimer.current);
    await Promise.all([
      api.setConversationModel(id, activeModel),
      api.setConversationSystemPrompt(id, systemPrompt),
      ...(chatSampling ? [api.setConversationSampling(id, chatSampling)] : []),
    ]);
    return id;
  };

  // Strumenti della conversazione aperta; quelli predefiniti per una nuova.
  useEffect(() => {
    api.grantedFolders().then((f) => setFolderCount(f.length)).catch(() => {});
    const load = activeId === null ? api.toolDefaults() : api.conversationTools(activeId);
    load.then(setToolSettings).catch(() => {});
  }, [activeId, visit]);

  const changeTools = async (next: ToolSettings) => {
    setToolSettings(next);
    let id = activeId;
    if (id === null) {
      id = await createConversation();
      setActiveId(id);
      refreshConversations().catch(() => {});
    }
    await api.setConversationTools(id, next).catch((e) => setError(String(e)));
  };

  const pickAttachments = async () => {
    const picked = await open({ multiple: true, title: t("Allega file"), filters: attachmentFilters() });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    await addAttachments(paths);
  };

  // File trascinati nella finestra: diventano allegati. La finestra di Tauri
  // riceve i percorsi veri (gli eventi HTML del browser non li danno).
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload;
        // Da un'altra pagina i file trascinati non sono per la chat.
        if (!activeRef.current) return;
        if (p.type === "enter" || p.type === "over") setDragging(true);
        else if (p.type === "leave") setDragging(false);
        else if (p.type === "drop") {
          setDragging(false);
          if (!canSendRef.current) return;
          addAttachmentsRef.current(p.paths);
        }
      })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const answer = (approval: Approval) => {
    if (!toolRequest) return;
    api.answerToolRequest(toolRequest.id, approval).catch(() => {});
    setToolRequest(null);
  };

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [messages, streaming, pendingUser]);

  /** Una conversazione nuova tiene il modello in uso e parte senza prompt di sistema. */
  const newConversation = async () => {
    const conversation = await api.createConversation();
    await api.setConversationModel(conversation.id, activeModel).catch(() => {});
    await refreshConversations();
    setActiveId(conversation.id);
  };

  /**
   * Ramifica in una chat nuova con le stesse impostazioni (modello, prompt di
   * sistema, strumenti). Da una risposta: la chat arriva fin lì. Da un messaggio
   * tuo: arriva alla risposta prima, e il messaggio torna nella casella da
   * rivedere e inviare.
   */
  const branchFrom = async (message: Message) => {
    if (activeId === null) return;
    setError(null);
    try {
      const upTo = message.role === "user" ? message.parentId : message.id;
      const current = conversations.find((c) => c.id === activeId)?.title ?? "";
      const title = t("{title} (ramo)", { title: current });
      // Il nucleo copia il prompt salvato: quello appena scritto non deve
      // aspettare il salvataggio ritardato.
      window.clearTimeout(promptSaveTimer.current);
      window.clearTimeout(samplingSaveTimer.current);
      await Promise.all([
        api.setConversationSystemPrompt(activeId, systemPrompt),
        api.setConversationSampling(activeId, chatSampling),
      ]);
      let id: number;
      if (upTo === null) {
        // Dal primo messaggio non c'è niente da copiare: una chat vuota che
        // riceve le impostazioni una per una, e sparisce se una non va.
        const tools = await api.conversationTools(activeId);
        id = (await api.createConversation()).id;
        try {
          await Promise.all([
            api.setConversationModel(id, activeModel),
            api.setConversationSystemPrompt(id, systemPrompt),
            api.setConversationSampling(id, chatSampling),
            api.setConversationTools(id, tools),
            api.renameConversation(id, title),
          ]);
        } catch (e) {
          await api.deleteConversation(id).catch(() => {});
          throw e;
        }
      } else {
        id = (await api.forkConversation(activeId, upTo, title)).id;
      }
      await refreshConversations();
      // Da un tuo messaggio: testo e allegati (immagini comprese) tornano
      // nella casella della chat nuova, da rivedere e inviare.
      if (message.role === "user") {
        incomingDraft.current = {
          id,
          draft: {
            text: message.content,
            attachments: message.attachments.map((a, index) => storedAttachmentRef(message.id, index, a.name)),
          },
        };
      }
      setActiveId(id);
    } catch (e) {
      setError(String(e));
    }
  };

  const removeConversation = async (id: number) => {
    await api.deleteConversation(id);
    // La sua bozza se ne va con lei.
    const dropped = id === activeId ? attachmentsRef.current : (drafts.current.get(id)?.attachments ?? []);
    drafts.current.delete(id);
    if (id === activeId) {
      attachmentsRef.current = [];
      draftRef.current = "";
      setDraft("");
      setAttachments([]);
    }
    releaseAudio(dropped);
    const list = await refreshConversations();
    if (id === activeId) setActiveId(list[0]?.id ?? null);
  };

  /** Segue una risposta in arrivo per la conversazione `id`. */
  const eventsFor = (id: number) => (event: StreamEvent) => {
    const isCurrent = activeIdRef.current === id;
    if (event.type === "text") {
      if (isCurrent) queueStream("text", event.text);
      pushReading(event.text);
    } else if (event.type === "reasoning") {
      if (isCurrent) queueStream("reasoning", event.text);
    } else if (event.type === "toolRequest") {
      if (isCurrent) flushStream();
      setToolRequest(event);
    } else if (event.type === "modelSwitch") {
      if (isCurrent) {
        const { from, to, reason } = event;
        setSwitches((list) => [...list, { from, to, reason }]);
      }
    } else if (event.type === "media") {
      // L'elemento in galleria viene allegato al messaggio `tool` e arriva con `saved`.
    } else if (event.type === "saved") {
      if (isCurrent) discardStream();
      // Tra un pezzo di risposta e l'altro (dopo uno strumento) la lettura fa una pausa.
      pushReading("\n\n");
      // Il nucleo ha salvato un pezzo di risposta o il risultato di uno
      // strumento: si rilegge l'archivio e si ricomincia a raccogliere il testo.
      api
        .getMessages(id)
        .then((saved) => {
          if (activeIdRef.current !== id) return;
          setMessages(saved);
          setPendingUser(null);
        })
        .catch(() => {});
      if (isCurrent) {
        setStreaming("");
        setReasoning("");
      }
    }
  };

  /** Invia il messaggio della casella, o `spokenText` se è stato appena detto a voce. */
  const send = async (spokenText?: string) => {
    const text = (spokenText ?? draft).trim();
    if (!text || generating || !preset || !canSend || audio.pendingFor(attachments) || audio.failedFor(attachments)) {
      if (spokenText) setDraft(spokenText);
      return;
    }
    // Se il messaggio è stato detto a voce, la risposta si legge da sola.
    const readAloud = spoken.current && (voice?.autoRead ?? true);
    spoken.current = false;
    let conversationId = activeId;
    try {
      if (conversationId === null) {
        conversationId = await createConversation();
        setActiveId(conversationId);
      }
    } catch (e) {
      setError(String(e));
      return;
    }
    const sent = attachments;
    const files = audio.toSend(sent);
    const transcripts = audio.idsOf(sent);
    draftRef.current = "";
    attachmentsRef.current = [];
    setDraft("");
    setAttachments([]);
    const id = conversationId;
    await reply(
      id,
      text,
      (onEvent) => api.sendMessage(id, text, files, sampling ?? preset.sampling, systemPrompt, activeModel, onEvent),
      readAloud,
    );
    // Il nucleo ha già letto le trascrizioni all'inizio dell'invio; si tengono
    // solo quelle eventualmente ancora usate dalla bozza di un'altra chat.
    const heldPaths = new Set([
      ...attachmentsRef.current,
      ...[...drafts.current.values()].flatMap((d) => d.attachments),
    ]);
    const heldIds = new Set(audio.idsOf([...heldPaths]));
    audio.forget(transcripts.filter((jobId) => !heldIds.has(jobId)));
  };

  /**
   * Rimanda un tuo messaggio, modificato (`text`) o così com'era, e rigenera
   * la risposta. Ciò che lo seguiva resta in un ramo a parte (frecce ‹ ›).
   */
  const resend = async (message: Message, text: string | null) => {
    if (activeId === null || generating || !preset || !canSend) return;
    const id = activeId;
    setEditing(null);
    // Ciò che segue sparisce subito: l'archivio lo cancella con la nuova risposta.
    setMessages((current) => current.filter((m) => m.id < message.id));
    await reply(id, text ?? message.content, (onEvent) =>
      api.resendMessage(id, message.id, text, sampling ?? preset.sampling, systemPrompt, activeModel, onEvent),
    );
  };

  /** Il lavoro comune all'invio di un messaggio nuovo e a quello di uno rimandato. */
  const reply = async (
    conversationId: number,
    shownText: string,
    start: (onEvent: (event: StreamEvent) => void) => Promise<SendOutcome>,
    readAloud = false,
  ) => {
    setGeneratingId(conversationId);
    setError(null);
    // Un messaggio nuovo ferma la lettura di prima; se è stato detto a voce,
    // la sua risposta si legge mentre arriva.
    reading.current = readAloud
      ? { key: `risposta-${Date.now()}`, text: "", timer: null, chain: Promise.resolve() }
      : null;
    if (!readAloud) api.stopReading().catch(() => {});
    setStats(null);
    setNotice(null);
    setSwitches([]);
    setExported(null);
    setPendingUser(shownText);
    setStreaming("");
    setReasoning("");
    try {
      const outcome = await start(eventsFor(conversationId));
      if (activeIdRef.current === conversationId) {
        setStats(outcome.stats);
        setNotice(outcome.notice);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setGeneratingId((cur) => (cur === conversationId ? null : cur));
      setToolRequest(null);
      // "Consenti sempre" cambia i permessi della conversazione nel nucleo.
      if (conversationId !== null && activeIdRef.current === conversationId) {
        api.conversationTools(conversationId).then((ts) => {
          if (activeIdRef.current === conversationId) setToolSettings(ts);
        }).catch(() => {});
      }
      // La fonte di verità è l'archivio: si rilegge quello che è stato salvato.
      if (conversationId !== null && activeIdRef.current === conversationId) {
        await api.getMessages(conversationId).then((msgs) => {
          if (activeIdRef.current === conversationId) setMessages(msgs);
        }).catch(() => {});
      }
      if (activeIdRef.current === conversationId) {
        setPendingUser(null);
        discardStream();
        setStreaming(null);
      }
      flushReading(true);
      refreshConversations().catch(() => {});
    }
  };

  /** Mostra un'altra versione di un messaggio, con il suo ramo. */
  const showBranch = async (messageId: number) => {
    if (activeId === null || generating) return;
    const id = activeId;
    setError(null);
    try {
      await api.switchBranch(id, messageId);
      setMessages(await api.getMessages(id));
    } catch (e) {
      setError(String(e));
    }
  };

  /** Salva la conversazione aperta come file Markdown (CH-9) o JSON, con tutti i rami. */
  const exportConversation = async () => {
    if (activeId === null) return;
    const title = conversations.find((c) => c.id === activeId)?.title ?? "conversazione";
    const path = await save({
      title: t("Esporta la conversazione"),
      defaultPath: `${safeFileName(tc(title))}.md`,
      filters: [
        { name: "Markdown", extensions: ["md"] },
        { name: t("JSON (tutti i rami)"), extensions: ["json"] },
      ],
    });
    if (!path) return;
    setError(null);
    try {
      await api.exportConversation(activeId, path, currentLanguage());
      setExported(path);
    } catch (e) {
      setError(String(e));
    }
  };

  // Comandi dalla tavolozza (Ctrl+K): ognuno vale una volta sola.
  const handledCommand = useRef<number | null>(null);
  useEffect(() => {
    if (!command || handledCommand.current === command.nonce) return;
    handledCommand.current = command.nonce;
    if (command.type === "new") newConversation().catch((e) => setError(String(e)));
    else if (command.type === "open") setActiveId(command.id);
    else if (command.type === "export") exportConversation().catch(() => {});
    // Le funzioni cambiano a ogni disegno: conta solo il comando nuovo.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [command]);

  // Consumo, ricavato dai messaggi salvati: sopravvive al riavvio dell'app.
  // Il contesto occupato è quello dell'ultima risposta: token letti + generati.
  const replies = messages.filter((m) => m.role === "assistant" && m.promptTokens != null);
  const lastReply = replies.length > 0 ? replies[replies.length - 1] : null;
  const contextUsed = lastReply ? (lastReply.promptTokens ?? 0) + (lastReply.completionTokens ?? 0) : null;
  const conversationCost = messages.reduce((sum, m) => sum + (m.costUsd ?? 0), 0);
  const lastMessage = messages.length > 0 ? messages[messages.length - 1] : null;
  const lastCost = lastMessage?.role === "assistant" ? lastMessage.costUsd : null;
  // La risposta si può rigenerare quando la conversazione finisce con il modello.
  const lastUser = [...messages].reverse().find((m) => m.role === "user") ?? null;
  const canRegenerate =
    !generating && canSend && lastUser !== null && lastMessage !== null && lastMessage.role !== "user";
  const lastShownAssistant = [...messages]
    .reverse()
    .find((m) => m.role === "assistant" && !(m.content === "" && m.toolCalls.length > 0));

  const calls = callsById(messages);
  // Una risposta fatta solo di chiamate a strumenti si vede già nelle righe dei risultati.
  const shown: Shown[] = messages
    .filter((m) => !(m.role === "assistant" && !m.content && m.toolCalls.length > 0))
    .map((m) => ({ ...m, key: `m${m.id}`, saved: m }));
  if (pendingUser !== null) {
    shown.push({ key: "pending-user", role: "user", content: pendingUser });
  }
  // Mentre si aspetta una conferma la risposta è ferma: niente bolla vuota.
  if (streaming !== null && !(toolRequest && !streaming)) {
    shown.push({ key: "streaming", role: "assistant", content: streaming, model: modelName });
  }

  return (
    <div className="chat">
      {dragging && (
        <div className="drop-overlay" aria-hidden>
          <div className="drop-hint">
            {canSendRef.current
              ? t("Lascia i file per allegarli al messaggio")
              : t("Scegli prima un modello pronto per allegare file")}
          </div>
        </div>
      )}
      <aside className="conversations">
        <button className="btn primary wide" onClick={newConversation}>
          {t("Nuova conversazione")}
        </button>
        <input
          type="search"
          className="conversation-search"
          placeholder={t("Cerca nelle conversazioni")}
          aria-label={t("Cerca nelle conversazioni")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <div className="conversation-list">
          {conversations.length === 0 && query && <p className="dim note">{t("Nessun risultato.")}</p>}
          {conversations.map((c) => (
            <div key={c.id} className={c.id === activeId ? "conversation active" : "conversation"}>
              {renaming?.id === c.id ? (
                <input
                  className="conversation-rename"
                  aria-label={t("Nuovo titolo")}
                  autoFocus
                  value={renaming.title}
                  onChange={(e) => setRenaming({ id: c.id, title: e.target.value })}
                  onBlur={commitRename}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") commitRename();
                    if (e.key === "Escape") setRenaming(null);
                  }}
                />
              ) : (
                <button
                  className="conversation-title"
                  aria-current={c.id === activeId ? "true" : undefined}
                  onClick={() => setActiveId(c.id)}
                  onDoubleClick={() => setRenaming({ id: c.id, title: c.title })}
                  onKeyDown={(e) => {
                    if (e.key === "F2") {
                      e.preventDefault();
                      setRenaming({ id: c.id, title: c.title });
                    }
                  }}
                  title={t("{title} — doppio clic o F2 per rinominare", { title: tc(c.title) })}
                >
                  {tc(c.title)}
                </button>
              )}
              <button
                className="conversation-delete"
                title={t("Elimina conversazione")}
                aria-label={t("Elimina la conversazione {title}", { title: tc(c.title) })}
                onClick={() => removeConversation(c.id)}
              >
                ×
              </button>
            </div>
          ))}
        </div>
      </aside>

      <section className="thread">
        <div className="chat-topbar">
          <div className="chat-topbar-title">
            <span>
              {activeId !== null
                ? tc(conversations.find((c) => c.id === activeId)?.title ?? t("Nuova conversazione"))
                : t("Nuova conversazione")}
            </span>
            {modelName && (
              <span className="chat-model-pill" title={modelName}>
                {modelName}
              </span>
            )}
          </div>
          <div className="row">
            <button
              className="btn compact"
              disabled={activeId === null || messages.length === 0 || generating}
              title={t("Salva la conversazione come file Markdown")}
              onClick={exportConversation}
            >
              {t("Esporta")}
            </button>
            <button
              className="btn compact"
              aria-expanded={inspectorOpen}
              onClick={() => setInspectorOpen((open) => !open)}
            >
              {inspectorOpen ? t("Nascondi pannello") : t("Strumenti e parametri")}
            </button>
          </div>
        </div>

        <div className="messages" role="log" aria-label={t("Messaggi")} aria-live="polite" aria-busy={generating}>
          {shown.length === 0 && (
            <div className="empty">
              <img className="empty-logo" src={logoUrl} alt="" />
              {canSend ? (
                <>
                  <p className="empty-title">{t("Di cosa parliamo?")}</p>
                  <p className="dim">{t("Scrivi un messaggio per iniziare.")}</p>
                </>
              ) : (
                <>
                  <p className="dim">{blockedReason}</p>
                  <button className="btn" onClick={onOpenModels}>
                    {t("Vai ai modelli")}
                  </button>
                </>
              )}
            </div>
          )}
          {shown.map((m) =>
            m.role === "tool" ? (
              <ToolResult key={m.key} message={m.saved!} call={calls.get(m.saved!.toolCallId ?? "")} />
            ) : (
              <div
                key={m.key}
                className={`message ${m.role}${isOccasion(m) ? " occasion" : ""}`}
                role="article"
                aria-label={roleLabel(m)}
              >
                <div className="message-role">
                  {roleLabel(m)}
                  {m.saved?.interrupted && <span className="dim"> · {t("risposta interrotta")}</span>}
                </div>
                {m.key === "streaming" && reasoning && !m.content && <div className="reasoning">{reasoning}</div>}
                {m.saved && m.saved.attachments.length > 0 && (
                  <div className="attachment-list">
                    {m.saved.attachments.map((a) => (
                      <span key={a.name} className="attachment">
                        <span aria-hidden="true">{a.kind === "image" ? "🖼" : "📄"}</span> {a.name}
                      </span>
                    ))}
                  </div>
                )}
                {m.role === "user" && editing && m.saved && editing.id === m.saved.id ? (
                  <div className="message-edit">
                    <textarea
                      aria-label={t("Modifica il messaggio")}
                      autoFocus
                      rows={3}
                      value={editing.text}
                      onChange={(e) => setEditing({ id: editing.id, text: e.target.value })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          if (editing.text.trim()) resend(m.saved!, editing.text.trim());
                        }
                        if (e.key === "Escape") setEditing(null);
                      }}
                    />
                    <div className="row">
                      <button className="btn" onClick={() => setEditing(null)}>
                        {t("Annulla")}
                      </button>
                      <button
                        className="btn primary"
                        disabled={!editing.text.trim() || !canSend}
                        onClick={() => resend(m.saved!, editing.text.trim())}
                      >
                        {t("Invia")}
                      </button>
                    </div>
                    <span className="dim note">{t("La risposta e i messaggi che seguono restano in un ramo a parte: li ritrovi con le frecce ‹ ›.")}</span>
                  </div>
                ) : m.role === "user" ? (
                  <div className="message-text">{m.content}</div>
                ) : m.content ? (
                  <Markdown text={m.content} streaming={m.key === "streaming"} />
                ) : m.saved && m.saved.toolCalls.length > 0 ? null : (
                  !reasoning && !toolRequest && <div className="dim">{t("Sto elaborando…")}</div>
                )}
                {m.saved && m.saved.siblings.length > 1 && !editing && (
                  <BranchSwitcher
                    siblings={m.saved.siblings}
                    current={m.saved.id}
                    disabled={generating}
                    onShow={showBranch}
                  />
                )}
                {m.saved && !editing && m.key !== "streaming" && (
                  <MessageActions
                    text={m.saved.content}
                    onEdit={
                      m.role === "user" && !generating && canSend
                        ? () => setEditing({ id: m.saved!.id, text: m.saved!.content })
                        : undefined
                    }
                    onRetry={
                      canRegenerate && m.saved.id === lastShownAssistant?.id ? () => resend(lastUser!, null) : undefined
                    }
                    onBranch={!generating && m.saved.toolCalls.length === 0 ? () => branchFrom(m.saved!) : undefined}
                    onRead={
                      m.role === "assistant" && m.saved.content.trim()
                        ? () => readMessage(`m${m.saved!.id}`, m.saved!.content)
                        : undefined
                    }
                    reading={speakingKey === `m${m.saved.id}`}
                  />
                )}
              </div>
            ),
          )}
          {toolRequest && <ToolRequestCard request={toolRequest} onAnswer={answer} />}
          {stats && !generating && <StatsLine stats={stats} cost={lastCost} />}
          {switches.map((s, i) => (
            <p key={i} className="notice" role="status">
              {t("«{from}» non ha risposto: risponde «{to}», dalla coda di riserva.", { from: s.from, to: s.to })}
              <span className="dim note block">{tc(s.reason)}</span>
            </p>
          ))}
          {notice && !generating && <p className="notice">{tc(notice)}</p>}
          {exported && <p className="dim note">{t("Conversazione salvata in {path}", { path: exported })}</p>}
          {error && (
            <p className="error pre" role="alert">
              {tc(error)}
              {isMicDeniedError(error) && (
                <button className="btn-link block" onClick={() => api.openMicrophonePrivacy().catch(() => {})}>
                  {t("Apri le impostazioni del microfono")}
                </button>
              )}
            </p>
          )}
          <div ref={bottomRef} />
        </div>

        <div className="composer-dock">
          <div className="composer-model-bar">
            <ModelPicker
              providers={providers}
              loadedName={primary?.modelName ?? null}
              localModels={status?.models}
              value={pickerModel}
              disabled={generating}
              onChange={chooseModel}
            />
            <UsageBar
              contextUsed={canSend ? contextUsed : null}
              contextTotal={contextTotal}
              cost={conversationCost}
            />
          </div>
          {attachments.length > 0 && (
            <div className="attachment-list composer-attachments">
              {attachments.map((path) => {
                const job = isAudioPath(path) ? audio.job(path) : null;
                const audioFile = isAudioPath(path);
                const failed = job?.phase === "failed" || job?.phase === "cancelled";
                return (
                  <span
                    key={path}
                    className={audioFile && job?.phase !== "done" ? "attachment audio-pending" : "attachment"}
                    title={job?.error ? tc(job.error) : path.startsWith("allegato:") ? attachmentName(path) : path}
                  >
                    {attachmentName(path)}
                    {audioFile && <span className={failed ? "error" : "dim"}> · {audioLabel(job)}</span>}
                    {job?.retryOnCpu && (
                      <button className="btn-link" onClick={() => audio.retryOnCpu(path)}>
                        {t("Trascrivi sul processore")}
                      </button>
                    )}
                    <button
                      className="conversation-delete"
                      aria-label={t("Togli {name}", { name: attachmentName(path) })}
                      onClick={() => removeAttachment(path)}
                    >
                      ×
                    </button>
                  </span>
                );
              })}
            </div>
          )}
          <PromptMenu
            key={`prompts-${visit}`}
            ref={promptMenu}
            conversationId={activeId}
            servers={toolSettings?.mcpServers ?? []}
            draft={draft}
            setDraft={setDraft}
            onError={setError}
          />
          <div className="composer">
            <button
              className="btn"
              title={t("Allega file di testo, PDF, immagini o audio")}
              aria-label={t("Allega file")}
              disabled={!canSend || generating}
              onClick={pickAttachments}
            >
              <span aria-hidden="true">📎</span>
            </button>
            <MicButton
              disabled={!canSend}
              shortcut={active ? (voice?.shortcut ?? "") : ""}
              onText={dictated}
              onError={setError}
              onNotice={setNotice}
            />
            <textarea
              value={draft}
              aria-label={t("Messaggio")}
              placeholder={canSend ? t("Scrivi un messaggio…") : (blockedReason ?? "")}
              title={t("Invio per inviare, Maiusc+Invio per andare a capo")}
              disabled={!canSend}
              rows={3}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                // Con il menu dei comandi / aperto, frecce e Invio scelgono il prompt.
                if (promptMenu.current?.handleKey(e)) {
                  e.preventDefault();
                  return;
                }
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  send();
                }
              }}
            />
            {speakingKey && (
              <button
                className="btn"
                title={t("Ferma la lettura")}
                aria-label={t("Ferma la lettura")}
                onClick={() => api.stopReading().catch(() => {})}
              >
                <span aria-hidden="true">⏹</span>
              </button>
            )}
            {generating ? (
              <button className="btn" onClick={() => api.stopGeneration(generatingId ?? activeId)}>
                {t("Interrompi")}
              </button>
            ) : (
              <button
                className="btn primary"
                disabled={!canSend || !preset || !draft.trim() || audio.pendingFor(attachments) || audio.failedFor(attachments)}
                title={audio.pendingFor(attachments) ? t("Aspetta che finisca la trascrizione dell'audio allegato") : undefined}
                onClick={() => send()}
              >
                {t("Invia")}
              </button>
            )}
          </div>
        </div>
      </section>

      <aside className={inspectorOpen ? "chat-inspector" : "chat-inspector closed"} aria-label={t("Strumenti e parametri")}>
        <div className="chat-inspector-head">
          <h2>{t("Strumenti e parametri")}</h2>
          <button
            type="button"
            className="btn-link"
            aria-label={t("Chiudi pannello")}
            onClick={() => setInspectorOpen(false)}
          >
            ×
          </button>
        </div>
        <div className="chat-inspector-body">
          {toolSettings && (
            <div className="inspector-block">
              <div className="inspector-block-title">
                <span>
                  {t("Strumenti e riserva")}
                  <InfoTip
                    text={t(
                      "Scegli quali strumenti, cartelle concesse, server MCP e modelli di riserva cloud può usare questa conversazione.",
                    )}
                  />
                </span>
                {folderCount > 0 && (
                  <button className="btn-link" onClick={onOpenSettings}>
                    {t("Cartelle ({n})", { n: folderCount })}
                  </button>
                )}
              </div>
              <ToolsBar
                key={`tools-${visit}`}
                settings={toolSettings}
                folderCount={folderCount}
                disabled={generating}
                onChange={changeTools}
                onOpenSettings={onOpenSettings}
                fallback
                layout="stacked"
              />
            </div>
          )}

          <div className="inspector-block">
            {preset && canSend ? (
              <ParamsPanel
                // Cambiando modello, chat o origine dei parametri i campi di testo
                // ripartono dai valori giusti.
                key={`${isCloud ? `${activeModel.providerId}/${activeModel.model}` : (loaded?.modelPath ?? "local")}|${activeId ?? "nuova"}|${chatSampling ? "chat" : "modello"}`}
                preset={chatSampling ? { ...preset, sampling: chatSampling } : preset}
                ownSampling={chatSampling !== null}
                onOwnSamplingChange={toggleChatSampling}
                loaded={isCloud ? null : loaded}
                systemPrompt={systemPrompt}
                onSystemPromptChange={changeSystemPrompt}
                companion={companionChat}
                supported={isCloud ? (provider?.supportedParams ?? []) : null}
                onChange={(next) => (chatSampling ? changeChatSampling(next.sampling) : onPresetChange(next))}
                onOpenModels={onOpenModels}
              />
            ) : (
              <p className="dim">{t("I parametri compaiono quando c'è un modello pronto a rispondere.")}</p>
            )}
          </div>
        </div>
      </aside>
    </div>
  );
}

type PickerProps = {
  /** Serve quando nella pagina ce n'è più di uno. */
  id?: string;
  providers: ProviderInfo[];
  loadedName: string | null;
  /** I modelli locali caricati: con più di uno si possono scegliere per nome (ADR 0029). */
  localModels?: LoadedModel[];
  /** Solo per gli agenti: modelli della libreria che l'agente carica da solo quando parte. */
  library?: ModelInfo[];
  value: ModelRef;
  disabled: boolean;
  onChange: (model: ModelRef) => void;
};

/** Scelta del modello a cui inviare i messaggi; si può cambiare a metà conversazione. */
export function ModelPicker({
  id = "model-picker",
  providers,
  loadedName,
  localModels = [],
  library = [],
  value,
  disabled,
  onChange,
}: PickerProps) {
  const encode = (model: ModelRef) =>
    JSON.stringify(model.kind === "local" ? ["local", model.path ?? ""] : ["cloud", model.providerId, model.model]);
  const decode = (text: string): ModelRef => {
    const parts = JSON.parse(text) as string[];
    if (parts[0] === "cloud") return { kind: "cloud", providerId: parts[1], model: parts[2] };
    return parts[1] ? { kind: "local", path: parts[1] } : { kind: "local" };
  };

  const current = encode(value);
  const same = (a: string, b: string) => samePath(a, b);
  // Con più modelli caricati ognuno si sceglie per nome; con uno solo basta "il principale".
  const named = localModels.length > 1 ? localModels : [];
  const toLoad = library.filter((m) => !named.some((l) => same(l.modelPath, m.path)));
  const known =
    value.kind === "local"
      ? !value.path ||
        named.some((m) => same(m.modelPath, value.path!)) ||
        toLoad.some((m) => same(m.path, value.path!))
      : providers.some((p) => p.id === value.providerId && p.models.some((m) => m.id === value.model));

  return (
    <div className="model-picker">
      <label htmlFor={id}>{t("Modello")}</label>
      <select id={id} value={current} disabled={disabled} onChange={(e) => onChange(decode(e.target.value))}>
        <optgroup label={t("Su questo computer")}>
          <option value={encode({ kind: "local" })}>
            {named.length > 0 && loadedName
              ? t("Il principale ({name})", { name: loadedName })
              : (loadedName ?? t("Nessun modello locale caricato"))}
          </option>
          {named.map((m) => (
            <option key={m.modelPath} value={encode({ kind: "local", path: m.modelPath })}>
              {m.modelName}
            </option>
          ))}
          {!known && value.kind === "local" && value.path && (
            <option value={current}>{t("{model} (non caricato)", { model: modelFileName(value.path) })}</option>
          )}
        </optgroup>
        {toLoad.length > 0 && (
          <optgroup label={t("Da caricare quando parte")}>
            {toLoad.map((m) => (
              <option key={m.path} value={encode({ kind: "local", path: m.path })}>
                {m.name}
              </option>
            ))}
          </optgroup>
        )}
        {providers
          .filter((p) => p.models.length > 0)
          .map((p) => (
            <optgroup key={p.id} label={p.hasKey ? p.name : t("{name} (chiave mancante)", { name: p.name })}>
              {p.models.map((m) => (
                <option key={m.id} value={encode({ kind: "cloud", providerId: p.id, model: m.id })}>
                  {m.name}
                </option>
              ))}
            </optgroup>
          ))}
        {!known && value.kind === "cloud" && (
          <option value={current}>{t("{model} (non disponibile)", { model: value.model })}</option>
        )}
      </select>
    </div>
  );
}

export const TOOL_LABELS: Record<string, string> = {
  list_folder: msg("Elenco della cartella"),
  read_file: msg("Lettura del file"),
  write_file: msg("Scrittura del file"),
  edit_file: msg("Modifica del file"),
  web_search: msg("Ricerca web"),
  read_web_page: msg("Lettura della pagina"),
  run_command: msg("Comando nel terminale"),
  restore_point: msg("Ripristino delle cartelle"),
  delegate_task: msg("Lavoro affidato a un agente"),
  search_documents: msg("Ricerca nei documenti"),
  load_skill: msg("Skill caricata"),
  read_skill_file: msg("File di una skill"),
  remember: msg("Ricordo salvato"),
  forget: msg("Ricordo tolto"),
  recall: msg("Ricerca nella memoria"),
  remind_me: msg("Promemoria preso"),
  look_at_screen: msg("Occhiata allo schermo"),
  create_audio: msg("Creazione file audio"),
  create_image: msg("Creazione immagine"),
  edit_image: msg("Modifica immagine"),
};

/**
 * Il messaggio con cui l'app fa parlare il companion di sua iniziativa
 * (ADR 0033, fase 4): non l'ha scritto l'utente.
 */
function isOccasion(m: { role: string; content: string }): boolean {
  return m.role === "user" && (m.content.startsWith("[Di sua iniziativa · ") || m.content.startsWith("[On its own initiative · "));
}

/** Chi ha scritto un messaggio. */
function roleLabel(m: { role: string; content: string; model?: string | null }): string {
  if (isOccasion(m)) return t("Di sua iniziativa");
  return m.role === "user" ? t("Tu") : (m.model ?? t("Modello"));
}

/** Nome leggibile di uno strumento dell'app o di un server MCP. */
export function toolLabel(name: string): string {
  return (TOOL_LABELS[name] && t(TOOL_LABELS[name])) ?? mcpToolLabel(name) ?? name;
}

/** Le chiamate a strumenti dei messaggi, per id: ogni risultato ritrova la sua. */
export function callsById(messages: Message[]): Map<string, ToolCall> {
  return new Map(messages.flatMap((m) => m.toolCalls.map((c): [string, ToolCall] => [c.id, c])));
}

/**
 * Il testo libero di una chiamata, se ne ha uno: per esempio il pensiero
 * scritto con `sequentialthinking`, che il server non ripete nel risultato.
 */
function callThought(args: unknown): string | null {
  if (!args || typeof args !== "object") return null;
  const thought = (args as Record<string, unknown>).thought;
  return typeof thought === "string" && thought.trim() ? thought : null;
}

/** Il risultato di uno strumento: una riga, con la richiesta e il contenuto da aprire a richiesta. */
export function ToolResult({ message, call }: { message: Message; call?: ToolCall }) {
  const label = message.toolName ? toolLabel(message.toolName) : t("Strumento");
  const args = call?.arguments;
  const hasArgs = !!args && typeof args === "object" && Object.keys(args).length > 0;
  const thought = callThought(args);
  // Tutto su una riga: con il JSON formattato dei server MCP la prima riga
  // sarebbe solo «[» o «{». Se c'è un pensiero, conta più dei contatori.
  const content = tcTool(message.content);
  const firstLine = (thought ?? content).replace(/\s+/g, " ").trim();
  const mediaIds = message.mediaIds ?? [];
  const details = (
    <details className={message.isError ? "tool-result failed" : "tool-result"}>
      <summary>
        <span className="tool-result-label">
          {message.isError
            ? message.toolName?.startsWith("mcp__")
              ? t("{label} · errore", { label })
              : message.toolName === "run_command"
                ? t("{label} non riuscito", { label })
                : t("{label} non riuscita", { label })
            : label}
        </span>
        <span className="dim"> · {firstLine.length > 90 ? `${firstLine.slice(0, 90)}…` : firstLine}</span>
      </summary>
      {hasArgs && (
        <>
          <div className="tool-section dim">{thought ? t("Pensiero") : t("Richiesta")}</div>
          <pre className={thought ? "tool-preview tool-thought" : "tool-preview"}>
            {thought ?? JSON.stringify(args, null, 2)}
          </pre>
          <div className="tool-section dim">{t("Risultato")}</div>
        </>
      )}
      <pre className="tool-preview">{content}</pre>
    </details>
  );
  if (mediaIds.length === 0) return details;
  return (
    <div className="tool-result-wrap">
      {details}
      <div className="tool-media-list">
        {mediaIds.map((id) => (
          <ToolMediaImage key={id} id={id} />
        ))}
      </div>
    </div>
  );
}

/** Immagine creata o modificata da uno strumento (`create_image`/`edit_image`), mostrata subito in chat. */
function ToolMediaImage({ id }: { id: number }) {
  const [url, setUrl] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);

  useEffect(() => {
    let created: string | null = null;
    let cancelled = false;
    api
      .mediaItemImage(id)
      .then((next) => {
        if (cancelled) {
          if (next) URL.revokeObjectURL(next);
          return;
        }
        created = next;
        setUrl(next);
        setMissing(!next);
      })
      .catch(() => !cancelled && setMissing(true));
    return () => {
      cancelled = true;
      if (created) URL.revokeObjectURL(created);
    };
  }, [id]);

  if (missing) {
    return <div className="tool-media-missing dim note">{t("Immagine non più presente in galleria.")}</div>;
  }
  if (!url) return null;
  return (
    <figure className="tool-media-card">
      <img className="tool-media-image" src={url} alt={t("Immagine creata")} />
      <figcaption className="row">
        <button className="btn-link" onClick={() => api.revealMediaItem(id).catch(() => {})}>
          {t("Mostra nella cartella")}
        </button>
      </figcaption>
    </figure>
  );
}

type UsageProps = { contextUsed: number | null; contextTotal: number | null; cost: number };

/** Contesto occupato dalla conversazione e, per i modelli a pagamento, costo stimato finora. */
function UsageBar({ contextUsed, contextTotal, cost }: UsageProps) {
  const showContext = contextUsed !== null && contextTotal !== null;
  if (!showContext && cost <= 0) return null;
  const percent = showContext ? Math.min(100, (contextUsed / Math.max(1, contextTotal)) * 100) : 0;

  return (
    <div className="context-meter">
      {showContext && (
        <>
          <span
            className="dim"
            title={t("Quando il contesto si riempie il modello non può più leggere tutta la conversazione")}
          >
            {t("Contesto occupato: {used} / {total} token", { used: contextUsed, total: contextTotal })}
          </span>
          <div
            className="meter-track"
            role="meter"
            aria-label={t("Contesto occupato")}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(percent)}
          >
            <div className={percent > 85 ? "meter-fill high" : "meter-fill"} style={{ width: `${percent}%` }} />
          </div>
        </>
      )}
      {cost > 0 && (
        <span
          className="dim"
          title={t("Stima dai prezzi di listino: la cifra addebitata dal servizio può essere diversa")}
        >
          {t("Costo stimato della conversazione: {cost}", { cost: usd(cost) })}
        </span>
      )}
    </div>
  );
}

type BranchProps = {
  siblings: number[];
  current: number;
  disabled: boolean;
  onShow: (messageId: number) => void;
};

/** "‹ 2/3 ›": le versioni di un messaggio, una per ramo. */
function BranchSwitcher({ siblings, current, disabled, onShow }: BranchProps) {
  const index = siblings.indexOf(current);
  return (
    <div className="branch-switcher dim">
      <button
        className="btn-link"
        disabled={disabled || index <= 0}
        aria-label={t("Versione precedente")}
        onClick={() => onShow(siblings[index - 1])}
      >
        ‹
      </button>
      <span>{t("{n} di {total}", { n: index + 1, total: siblings.length })}</span>
      <button
        className="btn-link"
        disabled={disabled || index >= siblings.length - 1}
        aria-label={t("Versione successiva")}
        onClick={() => onShow(siblings[index + 1])}
      >
        ›
      </button>
    </div>
  );
}

function StatsLine({ stats, cost }: { stats: GenerationStats; cost: number | null }) {
  const parts = [
    stats.tokensPerSecond != null && `${num(stats.tokensPerSecond, { maximumFractionDigits: 1 })} token/s`,
    stats.completionTokens != null && t("{n} token generati", { n: stats.completionTokens }),
    stats.promptTokens != null && t("{n} token letti", { n: stats.promptTokens }),
    cost != null && cost > 0 && t("circa {cost}", { cost: usd(cost) }),

  ].filter(Boolean);
  return parts.length > 0 ? <div className="stats dim">{parts.join(" · ")}</div> : null;
}
