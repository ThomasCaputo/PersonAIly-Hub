import { useState } from "react";
import {
  api,
  type CloudMediaProvider,
  type CloudMediaService,
  type MediaSettings,
  type MediaStatus,
} from "../api";
import { msg, t } from "../i18n";

// Servizi cloud per le immagini (ADR 0040, fase 3): OpenAI e Google Gemini.

export type MediaTarget = "local" | "cloud";

export const SERVICE_LABEL: Record<CloudMediaService, string> = {
  openAi: "OpenAI",
  google: "Google Gemini",
};

export const OPENAI_FORMATS = [
  { id: "auto", label: msg("Automatico") },
  { id: "1024x1024", label: msg("Quadrato (1:1) · 1024 × 1024") },
  { id: "1536x1024", label: msg("Orizzontale (3:2) · 1536 × 1024") },
  { id: "1024x1536", label: msg("Verticale (2:3) · 1024 × 1536") },
] as const;

export const OPENAI_QUALITIES = [
  { id: "auto", label: msg("Automatica") },
  { id: "low", label: msg("Bassa") },
  { id: "medium", label: msg("Media") },
  { id: "high", label: msg("Alta") },
] as const;

export const GOOGLE_FORMATS = [
  { id: "auto", label: msg("Automatico") },
  { id: "1:1", label: msg("Quadrato (1:1)") },
  { id: "4:3", label: msg("Orizzontale (4:3)") },
  { id: "3:4", label: msg("Verticale (3:4)") },
  { id: "16:9", label: msg("Panoramico (16:9)") },
  { id: "9:16", label: msg("Storia (9:16)") },
  { id: "3:2", label: msg("Foto (3:2)") },
  { id: "2:3", label: msg("Foto verticale (2:3)") },
] as const;

export const GOOGLE_QUALITIES = [
  { id: "auto", label: msg("Automatica") },
  { id: "1K", label: "1K" },
  { id: "2K", label: "2K" },
  { id: "4K", label: "4K" },
] as const;

export function cloudFormatsFor(service: CloudMediaService) {
  return service === "openAi" ? OPENAI_FORMATS : GOOGLE_FORMATS;
}

export function cloudQualitiesFor(service: CloudMediaService) {
  return service === "openAi" ? OPENAI_QUALITIES : GOOGLE_QUALITIES;
}

/** Sceglie il provider e il modello cloud attivi a partire da una selezione e dalle impostazioni. */
export function resolveCloudSelection(
  status: MediaStatus,
  providerId: string | null,
  modelId: string | null,
): { provider: CloudMediaProvider | null; model: string } {
  const providers = status.cloudProviders;
  const provider =
    providers.find((p) => p.id === providerId) ??
    providers.find((p) => p.id === status.settings.cloudProviderId) ??
    providers.find((p) => p.hasKey) ??
    providers[0] ??
    null;
  if (!provider) return { provider: null, model: "" };
  const model =
    provider.models.find((m) => m.id === modelId)?.id ??
    (provider.id === status.settings.cloudProviderId
      ? provider.models.find((m) => m.id === status.settings.cloudModel)?.id
      : undefined) ??
    provider.models[0]?.id ??
    "";
  return { provider, model };
}

/** Scelta esplicita tra questo PC (predefinito, GE-3) e un servizio cloud. */
export function TargetToggle({
  value,
  onChange,
}: {
  value: MediaTarget;
  onChange: (value: MediaTarget) => void;
}) {
  return (
    <div className="field">
      <div className="segmented" role="tablist" aria-label={t("Dove lavorare")}>
        <button
          type="button"
          role="tab"
          aria-selected={value === "local"}
          className={value === "local" ? "active" : ""}
          onClick={() => onChange("local")}
        >
          {t("Questo PC")}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={value === "cloud"}
          className={value === "cloud" ? "active" : ""}
          onClick={() => onChange("cloud")}
        >
          {t("Servizio cloud")}
        </button>
      </div>
    </div>
  );
}

/** Scelta del provider e del modello cloud, aggiornamento dell'elenco e avviso sui dati inviati. */
export function CloudModelFields({
  idPrefix,
  status,
  provider,
  model,
  sendsImage,
  onSelect,
  onSettings,
  onRefresh,
  onError,
}: {
  idPrefix: string;
  status: MediaStatus;
  provider: CloudMediaProvider | null;
  model: string;
  sendsImage: boolean;
  onSelect: (providerId: string, model: string) => void;
  onSettings: (patch: Partial<MediaSettings>) => void;
  onRefresh: () => void;
  onError: (error: string | null) => void;
}) {
  const [refreshing, setRefreshing] = useState(false);

  if (status.cloudProviders.length === 0 || !provider) {
    return (
      <div className="estimate bad">
        {t("Nessun servizio cloud per immagini configurato. Aggiungi OpenAI o Google AI Studio con la tua chiave API in Modelli → Provider cloud.")}
      </div>
    );
  }

  const refreshModels = async () => {
    setRefreshing(true);
    onError(null);
    try {
      await api.refreshMediaCloudModels(provider.id);
      onRefresh();
    } catch (e) {
      onError(String(e));
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <>
      <div className="estimate" role="note">
        {sendsImage
          ? t("L'immagine scelta e la descrizione lasciano questo PC e vengono inviate a {provider} ({service}). Il costo dipende dal tuo piano sul servizio.", {
              provider: provider.name,
              service: SERVICE_LABEL[provider.service],
            })
          : t("La descrizione lascia questo PC e viene inviata a {provider} ({service}). Il costo dipende dal tuo piano sul servizio.", {
              provider: provider.name,
              service: SERVICE_LABEL[provider.service],
            })}
      </div>

      {!provider.hasKey && (
        <div className="estimate bad">
          {t("Inserisci la chiave API di {name} in Modelli → Provider cloud.", { name: provider.name })}
        </div>
      )}

      {status.cloudProviders.length > 1 && (
        <div className="field">
          <label htmlFor={`${idPrefix}-cloud-provider`}>{t("Servizio cloud")}</label>
          <select
            id={`${idPrefix}-cloud-provider`}
            value={provider.id}
            onChange={(e) => {
              const next = status.cloudProviders.find((p) => p.id === e.target.value);
              if (!next) return;
              const nextModel = next.models[0]?.id ?? "";
              onSelect(next.id, nextModel);
              onSettings({ cloudProviderId: next.id, cloudModel: nextModel || null });
            }}
          >
            {status.cloudProviders.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({SERVICE_LABEL[p.service]}){!p.hasKey ? ` — ${t("chiave mancante")}` : ""}
              </option>
            ))}
          </select>
        </div>
      )}

      <div className="field">
        <label htmlFor={`${idPrefix}-cloud-model`}>{t("Modello cloud")}</label>
        <div className="row">
          <select
            id={`${idPrefix}-cloud-model`}
            value={model}
            onChange={(e) => {
              onSelect(provider.id, e.target.value);
              onSettings({ cloudProviderId: provider.id, cloudModel: e.target.value });
            }}
          >
            {provider.models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="btn-link"
            disabled={refreshing || !provider.hasKey}
            onClick={refreshModels}
          >
            {refreshing ? t("Aggiornamento…") : t("Aggiorna modelli")}
          </button>
        </div>
      </div>
    </>
  );
}
