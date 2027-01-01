// @vitest-environment happy-dom
//
// Prove della pagina Immagini e video (ADR 0040, fase 3): scelta locale di base,
// passaggio esplicito ai servizi cloud (OpenAI e Google), avvisi sui dati
// inviati, aggiornamento dei modelli cloud e limiti dei modi di modifica.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MediaStatus } from "./api";

type Handler = (args: Record<string, unknown>) => unknown;

const backend = vi.hoisted(() => ({
  handlers: {} as Record<string, Handler>,
  calls: [] as { cmd: string; args: Record<string, unknown> }[],
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    backend.calls.push({ cmd, args });
    const handler = backend.handlers[cmd];
    if (handler) return handler(args);
    return null;
  },
  Channel: class {
    onmessage: (event: unknown) => void = () => {};
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
const confirmMock = vi.hoisted(() => vi.fn(async () => true));
vi.mock("./dialogs", () => ({ confirmAction: confirmMock }));

const { MediaArea } = await import("./areas/MediaArea");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const BASE_STATUS: MediaStatus = {
  build: "master-test",
  recommendedVariant: "vulkan",
  variants: [{ variant: "vulkan", downloadBytes: 100 }],
  engines: [],
  active: null,
  settings: {
    variant: null,
    device: null,
    model: null,
    outputDir: null,
    pngMetadata: true,
    timings: {},
    editModel: null,
    inpaintModel: null,
    upscaleModel: null,
    videoModel: null,
    userModels: [],
    loras: [],
    cloudProviderId: null,
    cloudModel: null,
    cloudVideoProviderId: null,
    cloudVideoModel: null,
  },
  models: [],
  cloudProviders: [
    {
      id: "openai-1",
      name: "OpenAI",
      service: "openAi",
      hasKey: true,
      models: [
        { id: "gpt-image-2.5-flare", name: "GPT Image 2.5 Flare" },
        { id: "gpt-image-2.5-sunburst", name: "GPT Image 2.5 Sunburst" },
      ],
      fetched: false,
      videoModels: [
        { id: "sora-2", name: "Sora 2" },
        { id: "sora-2-pro", name: "Sora 2 Pro" },
      ],
      videoFetched: false,
    },
    {
      id: "google-1",
      name: "Google AI Studio",
      service: "google",
      hasKey: true,
      models: [{ id: "gemini-nano-banana-3", name: "Gemini Nano Banana 3" }],
      fetched: false,
      videoModels: [
        { id: "veo-3.1-generate-preview", name: "Veo 3.1" },
      ],
      videoFetched: false,
    },
  ],
  recommendedModel: null,
  recommendedByUse: {},
  memory: { ramTotalBytes: 16 * 1024 ** 3, gpuName: null, vramTotalBytes: null },
  outputDir: "/tmp/media",
  hasNvidia: false,
};

let root: Root;
let container: HTMLElement;

async function render() {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => root.render(<MediaArea />));
}

function button(label: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((b) => b.textContent === label);
  if (!found) throw new Error(`pulsante "${label}" non trovato`);
  return found;
}

async function setValue(element: HTMLTextAreaElement | HTMLSelectElement, value: string) {
  const proto = element instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLSelectElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(element, value);
  await act(async () => {
    element.dispatchEvent(new Event(element instanceof HTMLTextAreaElement ? "input" : "change", { bubbles: true }));
  });
}

beforeEach(() => {
  backend.calls = [];
  confirmMock.mockReset();
  confirmMock.mockResolvedValue(true);
  backend.handlers = {
    media_status: () => BASE_STATUS,
    media_activity: () => ({ jobs: [], downloads: [], installing: false, install: null, server: null }),
    media_items: () => [],
    start_image_job: () => 1,
    refresh_media_cloud_models: () => BASE_STATUS.cloudProviders[0].models,
  };
});

afterEach(() => {
  if (!container) return;
  act(() => root.unmount());
  container.remove();
});

describe("Immagini e video — servizi cloud (fase 3)", () => {
  it("si apre sempre in locale e permette di passare a Servizio cloud anche senza motore locale", async () => {
    await render();
    // GE-3: parte sempre su "Questo PC", anche se stable-diffusion.cpp non è installato.
    expect(button("Questo PC").getAttribute("aria-selected")).toBe("true");
    expect(container.textContent).toContain("installa stable-diffusion.cpp");

    // Passando al cloud mostra l'avviso sui dati e invia la richiesta con providerId e opzioni cloud.
    await act(async () => button("Servizio cloud").click());
    expect(container.textContent).toContain("La descrizione lascia questo PC e viene inviata a OpenAI (OpenAI)");

    await setValue(container.querySelector("#media-cloud-prompt")!, "Un gatto rosso su un tetto");
    await setValue(container.querySelector("#media-cloud-format")!, "1536x1024");
    await setValue(container.querySelector("#media-cloud-quality")!, "high");

    const createButtons = [...container.querySelectorAll("button")].filter((b) => b.textContent === "Crea");
    const submit = createButtons[createButtons.length - 1] as HTMLButtonElement;
    expect(submit.disabled).toBe(false);
    await act(async () => submit.click());

    const call = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(call?.args.request).toMatchObject({
      providerId: "openai-1",
      model: "gpt-image-2.5-flare",
      prompt: "Un gatto rosso su un tetto",
      cloudFormat: "1536x1024",
      cloudQuality: "high",
      mode: "create",
    });
  });

  it("in Modifica segnala i limiti di Google Gemini e dell'ingrandimento nel cloud", async () => {
    await render();
    await act(async () => button("Modifica").click());
    await act(async () => button("Servizio cloud").click());
    expect(container.textContent).toContain("L'immagine scelta e la descrizione lasciano questo PC");

    await act(async () => button("Ingrandisci").click());
    expect(container.textContent).toContain("L'ingrandimento ×2 o ×4 è disponibile solo in locale");

    await setValue(container.querySelector("#edit-cloud-provider")!, "google-1");
    await act(async () => button("Su una zona").click());
    expect(container.textContent).toContain("Google Gemini modifica solo a parole");
  });

  it("aggiorna l'elenco dei modelli cloud dal servizio", async () => {
    await render();
    await act(async () => button("Servizio cloud").click());
    await act(async () => button("Aggiorna modelli").click());
    const call = backend.calls.find((c) => c.cmd === "refresh_media_cloud_models");
    expect(call?.args).toEqual({ providerId: "openai-1" });
  });
});

describe("Immagini e video — Video → Crea (fase 4)", () => {
  it("apre la scheda Video in locale e chiede sempre conferma prima di un video cloud", async () => {
    await render();
    await act(async () => button("Video").click());
    // GE-3: anche nei video si parte sempre da "Questo PC".
    expect(button("Questo PC").getAttribute("aria-selected")).toBe("true");
    expect(container.textContent).toContain("installa stable-diffusion.cpp");

    // Passando al cloud sceglie OpenAI Sora e chiede conferma con durata e risoluzione.
    await act(async () => button("Servizio cloud").click());
    await setValue(container.querySelector("#video-cloud-prompt")!, "Un treno attraversa le montagne al tramonto");
    await setValue(container.querySelector("#video-cloud-duration")!, "8");

    // Se l'utente annulla la conferma, nessun lavoro parte.
    confirmMock.mockResolvedValueOnce(false);
    await act(async () => button("Crea video").click());
    expect(confirmMock).toHaveBeenCalledTimes(1);
    expect(confirmMock.mock.calls[0][0]).toContain("8 s");
    expect(confirmMock.mock.calls[0][0]).toContain("1280x720");
    expect(backend.calls.find((c) => c.cmd === "start_image_job")).toBeUndefined();

    // Con la conferma, il lavoro parte con mode "createVideo".
    confirmMock.mockResolvedValueOnce(true);
    await act(async () => button("Crea video").click());
    const call = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(call?.args.request).toMatchObject({
      mode: "createVideo",
      providerId: "openai-1",
      model: "sora-2",
      durationSecs: 8,
      cloudFormat: "1280x720",
      prompt: "Un treno attraversa le montagne al tramonto",
    });
  });

  it("invia una richiesta video locale con fotogrammi allineati (4n + 1) per Wan 2.2", async () => {
    backend.handlers.media_status = () => ({
      ...BASE_STATUS,
      active: "master-test-vulkan",
      models: [
        {
          id: "wan22-ti2v-5b-q4_k_m",
          name: "Wan 2.2 TI2V 5B",
          quant: "Q4_K_M",
          displayName: "Wan 2.2 TI2V 5B Q4_K_M",
          files: [],
          ready: true,
          downloadBytes: 8_500_000_000,
          missingBytes: 0,
          license: "Apache 2.0",
          licenseUrl: "https://huggingface.co/Wan-AI/Wan2.2-TI2V-5B",
          commercial: true,
          steps: 20,
          cfg: 5,
          negative: true,
          baseSide: 640,
          maxMegapixels: 0.95,
          sizeMultiple: 32,
          fast: true,
          memory: { gpuBytes: 1, tiledGpuBytes: 1, offloadGpuBytes: 1, offloadRamBytes: 1 },
          vramBytes: 1,
          fit: "gpu",
          secsPerStepMp: null,
          uses: ["createVideo"],
          user: false,
          reference: false,
          maskStrength: null,
          video: {
            width: 832,
            height: 480,
            fps: 24,
            defaultFrames: 49,
            maxFrames: 121,
            frameStep: 4,
            initImage: true,
            endImage: true,
          },
        },
      ],
    });
    await render();
    await act(async () => button("Video").click());
    await setValue(container.querySelector("#video-prompt")!, "Onde lente su una spiaggia");
    await act(async () => button("Crea video").click());

    const call = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(call?.args.request).toMatchObject({
      mode: "createVideo",
      model: "wan22-ti2v-5b-q4_k_m",
      width: 832,
      height: 480,
      fps: 24,
      videoFrames: 49,
      prompt: "Onde lente su una spiaggia",
    });
  });
});

describe("Immagini e video — Video → Modifica (fase 5)", () => {
  const VIDEO_EDIT_STATUS: MediaStatus = {
    ...BASE_STATUS,
    active: "master-test-vulkan",
    models: [
      {
        id: "wan21-vace-1.3b-q4_k_m",
        name: "Wan 2.1 VACE 1.3B",
        quant: "Q4_K_M",
        displayName: "Wan 2.1 VACE 1.3B Q4_K_M",
        files: [],
        ready: true,
        downloadBytes: 5_400_000_000,
        missingBytes: 0,
        license: "Apache 2.0",
        licenseUrl: "https://huggingface.co/Wan-AI/Wan2.1-VACE-1.3B",
        commercial: true,
        steps: 20,
        cfg: 5,
        negative: true,
        baseSide: 640,
        maxMegapixels: 0.95,
        sizeMultiple: 16,
        fast: true,
        memory: { gpuBytes: 1, tiledGpuBytes: 1, offloadGpuBytes: 1, offloadRamBytes: 1 },
        vramBytes: 1,
        fit: "gpu",
        secsPerStepMp: null,
        uses: ["editVideo"],
        user: false,
        reference: true,
        maskStrength: null,
        video: {
          width: 832,
          height: 480,
          fps: 16,
          defaultFrames: 49,
          maxFrames: 81,
          frameStep: 4,
          initImage: true,
          endImage: true,
        },
      },
      {
        id: "realesrgan-x4plus",
        name: "Real-ESRGAN",
        quant: "x4plus",
        displayName: "Real-ESRGAN x4plus",
        files: [],
        ready: true,
        downloadBytes: 67_000_000,
        missingBytes: 0,
        license: "BSD 3-Clause",
        licenseUrl: "https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE",
        commercial: true,
        steps: 1,
        cfg: 1,
        negative: false,
        baseSide: 512,
        maxMegapixels: 16,
        sizeMultiple: 1,
        fast: true,
        memory: { gpuBytes: 1, tiledGpuBytes: 1, offloadGpuBytes: 1, offloadRamBytes: 1 },
        vramBytes: 1,
        fit: "gpu",
        secsPerStepMp: null,
        uses: ["upscale"],
        user: false,
        reference: false,
        maskStrength: null,
        video: null,
      },
    ],
  };

  it("apre un video della galleria in Video → Modifica e avvia Cambia stile (Wan VACE) e Ingrandisci", async () => {
    backend.handlers.media_status = () => VIDEO_EDIT_STATUS;
    backend.handlers.media_items = () => [
      {
        id: 7,
        kind: "video",
        path: "/tmp/clip.mp4",
        prompt: "Onde al tramonto",
        negativePrompt: "",
        modelId: "wan22-ti2v-5b-q4_k_m",
        modelName: "Wan 2.2 TI2V 5B Q4_K_M",
        origin: "local",
        seed: 12,
        width: 832,
        height: 480,
        request: { mode: "createVideo", durationSecs: 4, fps: 16 },
        createdAt: "2026-12-13",
        exists: true,
      },
    ];
    backend.handlers.media_item_path = () => "/tmp/clip.mp4";
    backend.handlers.media_source_video_info = () => ({
      width: 832,
      height: 480,
      fps: 16,
      frameCount: 65,
      durationSecs: 4,
    });
    backend.handlers.media_source_video = () => new ArrayBuffer(0);

    await render();
    await act(async () => button("Video").click());
    // Apre la voce video in galleria e preme "Modifica" per mandarla a Video → Modifica.
    const thumb = container.querySelector(".media-thumb") as HTMLButtonElement;
    await act(async () => thumb.click());
    const editButtons = [...container.querySelectorAll("button")].filter((b) => b.textContent === "Modifica");
    await act(async () => editButtons[editButtons.length - 1].click());

    // Mostra i metadati del video e l'avviso sul taglio automatico a pezzi sovrapposti (> 49 fotogrammi).
    expect(container.textContent).toContain("clip.mp4");
    expect(container.textContent).toContain("832 × 480");
    expect(container.textContent).toContain("65 fotogrammi");
    expect(container.textContent).toContain("pezzi sovrapposti");

    // 1. Cambia stile in locale con Wan 2.1 VACE.
    await setValue(container.querySelector("#video-edit-prompt")!, "In stile acquerello luminoso");
    await act(async () => button("Modifica video").click());
    const styleCall = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(styleCall?.args.request).toMatchObject({
      mode: "editVideo",
      model: "wan21-vace-1.3b-q4_k_m",
      sourceVideo: "/tmp/clip.mp4",
      prompt: "In stile acquerello luminoso",
      strength: 0.85,
    });

    // 2. Passa a Ingrandisci video (Real-ESRGAN ×2).
    backend.calls = [];
    await act(async () => button("Ingrandisci").click());
    expect(container.textContent).toContain("1664 × 960");
    await act(async () => button("Ingrandisci video").click());
    const upCall = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(upCall?.args.request).toMatchObject({
      mode: "upscaleVideo",
      model: "realesrgan-x4plus",
      sourceVideo: "/tmp/clip.mp4",
      scale: 2,
    });
  });

  it("in Video → Modifica nel cloud segnala che Ingrandisci è solo locale e chiede conferma per Continua/Remix", async () => {
    backend.handlers.media_status = () => VIDEO_EDIT_STATUS;
    backend.handlers.media_items = () => [
      {
        id: 8,
        kind: "video",
        path: "/tmp/sora.mp4",
        prompt: "Città piovosa",
        negativePrompt: "",
        modelId: "sora-2",
        modelName: "Sora 2",
        origin: "OpenAI",
        seed: null,
        width: 1280,
        height: 720,
        request: { mode: "createVideo", providerId: "openai-1", cloudVideoId: "vid_sora_9" },
        createdAt: "2026-12-13",
        exists: true,
      },
    ];
    backend.handlers.media_item_path = () => "/tmp/sora.mp4";
    backend.handlers.media_source_video_info = () => ({
      width: 1280,
      height: 720,
      fps: 24,
      frameCount: 96,
      durationSecs: 4,
    });
    backend.handlers.media_source_video = () => new ArrayBuffer(0);

    await render();
    await act(async () => button("Video").click());
    await act(async () => (container.querySelector(".media-thumb") as HTMLButtonElement).click());
    const editButtons = [...container.querySelectorAll("button")].filter((b) => b.textContent === "Modifica");
    await act(async () => editButtons[editButtons.length - 1].click());

    await act(async () => button("Servizio cloud").click());
    // Riconosce il remix nativo OpenAI per il video Sora dalla galleria.
    expect(container.textContent).toContain("remix del video originale");

    await act(async () => button("Ingrandisci").click());
    expect(container.textContent).toContain("disponibile solo in locale");

    // Torna a Cambia stile e avvia il remix con conferma obbligatoria.
    await act(async () => button("Cambia stile").click());
    await setValue(container.querySelector("#video-edit-prompt")!, "Aggiungi riflessi neon sull'asfalto");
    confirmMock.mockResolvedValueOnce(true);
    await act(async () => button("Modifica video").click());
    expect(confirmMock).toHaveBeenCalledTimes(1);
    const call = backend.calls.find((c) => c.cmd === "start_image_job");
    expect(call?.args.request).toMatchObject({
      mode: "editVideo",
      providerId: "openai-1",
      model: "sora-2",
      sourceVideo: "/tmp/sora.mp4",
      cloudVideoId: "vid_sora_9",
      prompt: "Aggiungi riflessi neon sull'asfalto",
    });
  });
});

describe("Immagini e video — Strumenti in chat e agenti (fase 6)", () => {
  it("nelle Impostazioni parte in locale e permette di scegliere un servizio cloud per create_image / edit_image", async () => {
    await render();
    const select = container.querySelector<HTMLSelectElement>("#media-tool-target");
    expect(select).not.toBeNull();
    // GE-3: di base usa i modelli locali della pagina.
    expect(select!.value).toBe("");
    expect(container.textContent).toContain("Usa i modelli locali scelti in questa pagina");

    await setValue(select!, "openai-1");
    const save = backend.calls.find((c) => c.cmd === "set_media_settings");
    expect(save?.args.settings).toMatchObject({
      toolProviderId: "openai-1",
      toolCloudModel: "gpt-image-2.5-flare",
    });
  });
});
