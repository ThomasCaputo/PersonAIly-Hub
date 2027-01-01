// Collegamento al nucleo di PersonAIly Hub tramite l'API locale.
// Non usa `vscode`: si può provare con Node da solo (vedi test/).

import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { InstallInfo, LockInfo } from "../../../packages/api-client";
import { t, tc } from "./i18n";

/** Contenuto di `core.lock`, scritto da chi ha avviato il nucleo. */
export type { LockInfo };

/** Errore restituito dall'API, con il suo codice HTTP (0 = nucleo irraggiungibile). */
export class CoreError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

/** Deve restare uguale a `APP_IDENTIFIER` in `crates/core/src/instance.rs`. */
export const APP_IDENTIFIER = "dev.personaily.hub";

/** La cartella dati dell'app, la stessa usata dal nucleo. */
export function defaultDataDir(env: NodeJS.ProcessEnv = process.env, platform = process.platform): string {
  if (platform === "win32") return join(env.APPDATA ?? "", APP_IDENTIFIER);
  if (platform === "darwin") return join(env.HOME ?? "", "Library", "Application Support", APP_IDENTIFIER);
  return join(env.XDG_DATA_HOME ?? join(env.HOME ?? "", ".local", "share"), APP_IDENTIFIER);
}

/**
 * Dove trovare `app-server`, nell'ordine: il percorso indicato nelle
 * impostazioni; quello annotato dall'app desktop a ogni avvio (`install.json`
 * nella cartella dati); la cartella in cui l'installer mette l'app.
 * Vuoto se non si trova.
 */
export function findServer(
  configured: string,
  dataDir: string,
  env: NodeJS.ProcessEnv = process.env,
  platform = process.platform,
  exists: (path: string) => boolean = existsSync,
): string {
  if (configured.trim()) return configured.trim();
  try {
    const info = JSON.parse(readFileSync(join(dataDir, "install.json"), "utf8")) as Partial<InstallInfo>;
    if (typeof info.serverPath === "string" && exists(info.serverPath)) return info.serverPath;
  } catch {
    // L'app non è mai stata aperta, o è una versione senza app-server.
  }
  if (platform === "win32" && env.LOCALAPPDATA) {
    const installed = join(env.LOCALAPPDATA, "PersonAIly Hub", "app-server.exe");
    if (exists(installed)) return installed;
  }
  if (platform === "linux") {
    for (const installed of [
      "/usr/bin/app-server",
      "/usr/local/bin/app-server",
      ...(env.HOME ? [join(env.HOME, ".local", "bin", "app-server")] : []),
    ]) {
      if (exists(installed)) return installed;
    }
  }
  return "";
}

export function readLock(dataDir: string): LockInfo | null {
  try {
    const lock = JSON.parse(readFileSync(join(dataDir, "core.lock"), "utf8"));
    return typeof lock.port === "number" && typeof lock.token === "string" ? lock : null;
  } catch {
    return null;
  }
}

/** Confronta due percorsi: insensibile alle maiuscole su Windows, esatto su Linux/macOS. */
export function samePath(a: string | null | undefined, b: string | null | undefined): boolean {
  if (!a || !b) return false;
  const win = /^[a-zA-Z]:[\\/]|^\\\\/.test(a) || /^[a-zA-Z]:[\\/]|^\\\\/.test(b);
  return win ? a.replace(/\//g, "\\").toLowerCase() === b.replace(/\//g, "\\").toLowerCase() : a === b;
}

/** `true` se il processo esiste ancora. */
export function processAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    // EPERM: esiste, ma appartiene a un altro utente.
    return (e as NodeJS.ErrnoException).code === "EPERM";
  }
}

/** Verifica con una richiesta rapida che `lock` punti davvero a un nucleo PersonAIly Hub vivo (evita falsi positivi da PID riciclati). */
async function probeLock(lock: LockInfo): Promise<boolean> {
  try {
    const response = await fetch(`http://127.0.0.1:${lock.port}/api/info`, {
      headers: { Authorization: `Bearer ${lock.token}` },
      signal: AbortSignal.timeout(1500),
    });
    return response.ok;
  } catch {
    return false;
  }
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export interface CoreOptions {
  dataDir: () => string;
  /** Percorso di `app-server`; vuoto se non configurato. */
  serverPath: () => string;
  log: (line: string) => void;
}

/** Un evento di un flusso SSE: nome (`message` se assente) e dati. */
export type SseHandler = (event: string, data: string) => void;

/** Legge un flusso Server-Sent Events e chiama `onEvent` per ogni evento completo. */
export async function readSse(body: ReadableStream<Uint8Array>, onEvent: SseHandler): Promise<void> {
  const decoder = new TextDecoder();
  let buffer = "";
  const flush = (block: string) => {
    let name = "message";
    const data: string[] = [];
    for (const line of block.split(/\r?\n/)) {
      if (line.startsWith(":")) continue; // commento (keep-alive)
      if (line.startsWith("event:")) name = line.slice(6).trim();
      else if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
    }
    if (data.length > 0) onEvent(name, data.join("\n"));
  };
  const reader = body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let end: number;
    while ((end = buffer.search(/\r?\n\r?\n/)) >= 0) {
      const block = buffer.slice(0, end);
      buffer = buffer.slice(end).replace(/^\r?\n\r?\n/, "");
      flush(block);
    }
  }
  if (buffer.trim()) flush(buffer);
}

/** Client dell'API locale: trova il nucleo (o lo avvia) e gli manda le richieste. */
export class CoreClient {
  private lock: LockInfo | null = null;
  private starting: Promise<LockInfo> | null = null;
  /** `true` se il nucleo senza interfaccia l'ha avviato questa estensione. */
  spawnedByUs = false;

  constructor(private readonly options: CoreOptions) {}

  /** Il nucleo in esecuzione; se non c'è, avvia `app-server` e aspetta che sia pronto. */
  async ensure(): Promise<LockInfo> {
    if (this.lock && processAlive(this.lock.pid)) return this.lock;
    this.starting ??= this.connect().finally(() => (this.starting = null));
    return this.starting;
  }

  private async connect(): Promise<LockInfo> {
    const dataDir = this.options.dataDir();
    const existing = readLock(dataDir);
    if (existing && processAlive(existing.pid) && (await probeLock(existing))) {
      this.lock = existing;
      return existing;
    }
    const serverPath = findServer(this.options.serverPath(), dataDir);
    if (!serverPath) {
      const binary = process.platform === "win32" ? "app-server.exe" : "app-server";
      throw new CoreError(
        t(
          "Il nucleo di PersonAIly Hub non è attivo e {binary} non si trova. Apri l'app desktop, oppure indica nell'impostazione “personailyHub.serverPath” il percorso di {binary} per avviarlo senza app.",
          { binary },
        ),
        0,
      );
    }
    this.options.log(t("Avvio del nucleo senza interfaccia: {path}", { path: serverPath }));
    let spawnFailure: string | null = null;
    let spawnedPid: number | undefined;
    try {
      const child = spawn(serverPath, ["--data-dir", dataDir], {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      });
      spawnedPid = child.pid;
      child.once("error", (e) => {
        spawnFailure = e.message;
        this.options.log(t("Avvio non riuscito: {error}", { error: e.message }));
      });
      child.once("exit", (code, signal) => {
        if (!this.lock) {
          spawnFailure ??= `codice ${code ?? signal ?? "?"}`;
        }
      });
      child.unref();
    } catch (e) {
      throw new CoreError(t("Impossibile avviare {path}: {error}", { path: serverPath, error: (e as Error).message }), 0);
    }
    for (let i = 0; i < 100; i++) {
      if (spawnFailure !== null) {
        throw new CoreError(t("Impossibile avviare {path}: {error}", { path: serverPath, error: spawnFailure }), 0);
      }
      await sleep(200);
      const lock = readLock(dataDir);
      if (lock && processAlive(lock.pid) && (await probeLock(lock))) {
        this.lock = lock;
        this.spawnedByUs = lock.kind === "server" && (spawnedPid === undefined || lock.pid === spawnedPid);
        return lock;
      }
    }
    throw new CoreError(t("Il nucleo senza interfaccia non è partito entro 20 secondi."), 0);
  }

  private async fetch(path: string, init: RequestInit, retry = true): Promise<Response> {
    const lock = await this.ensure();
    const headers = {
      Authorization: `Bearer ${lock.token}`,
      "Content-Type": "application/json",
      ...(init.headers as Record<string, string> | undefined),
    };
    let response: Response;
    try {
      response = await fetch(`http://127.0.0.1:${lock.port}${path}`, { ...init, headers });
    } catch (e) {
      if ((e as Error).name === "AbortError") throw e;
      // Il nucleo può essere cambiato (l'app ha preso il posto di app-server):
      // si rilegge il file di blocco e si riprova una volta.
      this.lock = null;
      if (retry) return this.fetch(path, init, false);
      throw new CoreError(t("Il nucleo non risponde: {error}", { error: (e as Error).message }), 0);
    }
    if (response.status === 401 && retry) {
      // Token rigenerato dall'app: è già nel nuovo file di blocco.
      this.lock = null;
      return this.fetch(path, init, false);
    }
    if (!response.ok) {
      const text = await response.text();
      let message = text;
      try {
        message = JSON.parse(text).error?.message ?? text;
      } catch {
        // Non è JSON: si mostra il testo così com'è.
      }
      throw new CoreError(message ? tc(message) : t("Errore {status}", { status: String(response.status) }), response.status);
    }
    return response;
  }

  async request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
    const response = await this.fetch(path, {
      method,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
    if (response.status === 204 || response.status === 202) return undefined as T;
    return (await response.json()) as T;
  }

  /** Una richiesta che risponde con un flusso SSE. */
  async stream(path: string, body: unknown, onEvent: SseHandler, signal?: AbortSignal): Promise<void> {
    const response = await this.fetch(path, { method: "POST", body: JSON.stringify(body), signal });
    if (!response.body) throw new CoreError(t("Risposta vuota dal nucleo."), 0);
    await readSse(response.body, onEvent);
  }

  /** Chiude il nucleo senza interfaccia, se l'ha avviato questa estensione. */
  async shutdownIfOurs(): Promise<void> {
    if (!this.spawnedByUs || !this.lock || this.lock.kind !== "server") return;
    try {
      await this.request("POST", "/api/shutdown");
    } catch {
      // Già chiuso o sostituito dall'app: niente da fare.
    }
  }
}
