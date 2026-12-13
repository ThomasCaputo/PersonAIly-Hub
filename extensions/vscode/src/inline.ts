// Completamento del codice in linea (VS-6): mentre si scrive, il modello
// locale propone il seguito in grigio; Tab lo accetta. Il nucleo usa
// l'endpoint "fill-in-the-middle" di llama-server: serve un modello per il
// codice (per esempio Qwen2.5-Coder). Spento di base: si accende con
// l'impostazione "personailyHub.inlineCompletion".

import * as vscode from "vscode";
import type { InfillBody, InfillReply, RuntimeStatus } from "../../../packages/api-client";
import { CoreError, type CoreClient } from "./core";
import { t, tc } from "./i18n";
import { cleanCompletion, contextAround, looksLikeCodeModel } from "./infill";

/** Ogni quanto, al massimo, si guarda quale modello sta completando. */
const MODEL_CHECK_MS = 60_000;

/** Attesa prima di chiedere: si risparmia il modello mentre si scrive veloce. */
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export class InlineCompletion implements vscode.InlineCompletionItemProvider {
  /** L'ultimo errore mostrato: lo stesso non si ripete a ogni tasto. */
  private shownError: string | null = null;
  /** I modelli già segnalati come poco adatti, e quando si è guardato l'ultima volta. */
  private readonly warnedModels = new Set<string>();
  private lastModelCheck = 0;

  constructor(
    private readonly core: CoreClient,
    private readonly config: () => vscode.WorkspaceConfiguration,
    private readonly log: (line: string) => void,
  ) {}

  async provideInlineCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position,
    _context: vscode.InlineCompletionContext,
    token: vscode.CancellationToken,
  ): Promise<vscode.InlineCompletionItem[]> {
    if (!this.config().get<boolean>("inlineCompletion")) return [];
    await sleep(this.config().get<number>("inlineCompletionDelay") ?? 300);
    if (token.isCancellationRequested) return [];

    const { prefix, suffix } = contextAround(document.getText(), document.offsetAt(position));
    if (!prefix.trim()) return [];
    // Scrivendo ancora, VS Code annulla la richiesta: la si chiude, e il
    // nucleo smette di generare.
    const abort = new AbortController();
    const subscription = token.onCancellationRequested(() => abort.abort());
    try {
      const body: InfillBody = { prefix, suffix, maxTokens: 128 };
      const reply = await this.core.request<InfillReply>("POST", "/api/infill", body, abort.signal);
      this.shownError = null;
      void this.checkModel();
      const text = cleanCompletion(reply.text, suffix);
      if (!text || token.isCancellationRequested) return [];
      return [new vscode.InlineCompletionItem(text, new vscode.Range(position, position))];
    } catch (e) {
      if ((e as Error).name === "AbortError") return [];
      const message = (e as Error).message;
      this.log(t("Completamento in linea: {error}", { error: message }));
      // Senza modello caricato si tace; un modello inadatto lo si dice una volta.
      if (e instanceof CoreError && e.status === 400 && message !== this.shownError) {
        this.shownError = message;
        const quiet = [tc("Nessun modello locale caricato."), tc("Il modello locale si sta caricando: aspetta.")];
        if (!quiet.includes(message)) {
          vscode.window.showWarningMessage(`PersonAIly Hub: ${message}`);
        }
      }
      return [];
    } finally {
      subscription.dispose();
    }
  }

  /**
   * Avvisa, una volta per modello, se quello caricato non sembra un modello
   * per il codice: risponderebbe, ma con proposte senza senso. Non blocca nulla.
   */
  private async checkModel(): Promise<void> {
    const now = Date.now();
    if (now - this.lastModelCheck < MODEL_CHECK_MS) return;
    this.lastModelCheck = now;
    try {
      const status = await this.core.request<RuntimeStatus>("GET", "/api/status");
      const model = status.loaded;
      if (!model || this.warnedModels.has(model.modelPath)) return;
      if (looksLikeCodeModel(`${model.modelName} ${model.modelPath}`)) return;
      this.warnedModels.add(model.modelPath);
      vscode.window.showWarningMessage(
        t(
          "PersonAIly Hub: {model} non sembra un modello per il codice: le proposte in linea potrebbero essere poco utili. Per il completamento in linea carica un modello come Qwen2.5-Coder.",
          { model: model.modelName },
        ),
      );
    } catch (e) {
      this.log(t("Completamento in linea: {error}", { error: (e as Error).message }));
    }
  }
}
