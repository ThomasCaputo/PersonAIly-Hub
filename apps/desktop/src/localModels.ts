// I modelli locali della libreria, come li mostrano le pagine diverse dalla
// pagina Modelli: solo quelli da chat, con il loro nome leggibile.

import { useEffect, useState } from "react";
import { api, modelFileName, type ModelInfo } from "./api";

/**
 * Architetture GGUF dei modelli fatti solo per gli embedding (BERT e simili):
 * non sanno rispondere, quindi non si propongono per chat, agenti e
 * pianificazioni. Restano sceglibili in Impostazioni → Documenti consultabili.
 */
const EMBEDDING_ONLY = /bert|t5encoder/i;

export function isChatModel(model: Pick<ModelInfo, "architecture">): boolean {
  return !model.architecture || !EMBEDDING_ONLY.test(model.architecture);
}

/** I modelli da chat della libreria; si leggono una volta per componente. */
export function useChatModels(): ModelInfo[] {
  const [models, setModels] = useState<ModelInfo[]>([]);
  useEffect(() => {
    let live = true;
    api
      .listModels()
      .then((all) => live && setModels(all.filter(isChatModel)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  return models;
}

/** Il nome di un modello locale come altrove nell'app («Qwen2.5 7B Instruct»), o quello del file. */
export function localModelName(path: string, library: ModelInfo[]): string {
  const key = path.toLowerCase();
  return library.find((m) => m.path.toLowerCase() === key)?.name ?? modelFileName(path);
}
