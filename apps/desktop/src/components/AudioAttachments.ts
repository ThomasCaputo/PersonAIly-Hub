import { useCallback, useEffect, useRef, useState } from "react";
import { api, isAudioPath, transcriptionRef, type TranscriptionJob } from "../api";
import { num, t } from "../i18n";
import { clock, jobPercent } from "../transcription";

/** Ogni quanto si legge l'avanzamento delle trascrizioni degli allegati. */
const POLL_MS = 1000;
/** Come `MAX_TEXT_CHARS` nel nucleo: oltre, l'allegato di testo si accorcia. */
const MAX_ATTACHMENT_CHARS = 150_000;

/**
 * I file audio allegati in chat (ADR 0031): si trascrivono appena allegati,
 * non all'invio, perché durano minuti. All'invio al loro posto va la
 * trascrizione, come allegato di testo; nel messaggio salvato resta il testo.
 */
export function useAudioAttachments(onError: (error: string) => void) {
  /** Percorso del file audio → numero del lavoro. */
  const [jobIds, setJobIds] = useState<Record<string, number>>({});
  const [jobs, setJobs] = useState<Record<number, TranscriptionJob>>({});
  const errorRef = useRef(onError);
  errorRef.current = onError;
  const idsRef = useRef(jobIds);
  idsRef.current = jobIds;

  const start = useCallback(async (path: string, forceCpu: boolean) => {
    try {
      const id = await api.startTranscription(path, forceCpu, true);
      setJobIds((current) => ({ ...current, [path]: id }));
    } catch (e) {
      errorRef.current(String(e));
      return false;
    }
    return true;
  }, []);

  /** Avvia la trascrizione dei file audio tra `paths`; restituisce i percorsi da tenere. */
  const add = useCallback(
    async (paths: string[]) => {
      const kept: string[] = [];
      for (const path of paths) {
        if (!isAudioPath(path) || (await start(path, false))) kept.push(path);
      }
      return kept;
    },
    [start],
  );

  /** Toglie un allegato: la sua trascrizione si ferma. */
  const remove = useCallback((path: string) => {
    const id = idsRef.current[path];
    if (id !== undefined) api.dismissTranscription(id).catch(() => {});
    setJobIds((current) => {
      const { [path]: _, ...rest } = current;
      return rest;
    });
  }, []);

  /**
   * Dopo l'invio i lavori non servono più: il testo è nel messaggio. Si
   * indicano per numero, preso all'invio: durante la risposta lo stesso file
   * può essere allegato di nuovo, con un lavoro nuovo da non toccare.
   */
  const forget = useCallback((ids: number[]) => {
    for (const id of ids) api.dismissTranscription(id).catch(() => {});
    setJobIds((current) =>
      Object.fromEntries(Object.entries(current).filter(([, id]) => !ids.includes(id))),
    );
  }, []);

  // Lasciando la chat gli allegati si perdono: le loro trascrizioni si
  // fermano, invece di occupare la coda (e GPU o processore) senza che la
  // pagina Trascrizione le mostri.
  useEffect(
    () => () => {
      for (const id of Object.values(idsRef.current)) api.dismissTranscription(id).catch(() => {});
    },
    [],
  );

  const retryOnCpu = useCallback(
    async (path: string) => {
      const old = jobIds[path];
      if (old !== undefined) await api.dismissTranscription(old).catch(() => {});
      await start(path, true);
    },
    [jobIds, start],
  );

  const ids = Object.values(jobIds);
  const working = (id: number) => {
    const job = jobs[id];
    return !job || job.phase === "queued" || job.phase === "running";
  };
  const pending = ids.some(working);

  // Si legge l'avanzamento solo finché qualcosa lavora.
  useEffect(() => {
    if (ids.length === 0) return;
    let stopped = false;
    const poll = () =>
      api
        .transcriptionActivity()
        .then((activity) => {
          if (stopped) return;
          setJobs(Object.fromEntries(activity.jobs.filter((j) => ids.includes(j.id)).map((j) => [j.id, j])));
        })
        .catch(() => {});
    poll();
    if (!pending) return;
    const timer = window.setInterval(poll, POLL_MS);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
    // `ids` cambia con `jobIds`: basta seguirne il contenuto.
  }, [ids.join(","), pending]);

  const job = (path: string): TranscriptionJob | null => {
    const id = jobIds[path];
    return id === undefined ? null : (jobs[id] ?? null);
  };

  // Ogni conversazione ha i suoi allegati (la bozza resta con lei): l'invio
  // aspetta solo quelli tra `paths`.
  const idsIn = (paths: string[]) => paths.flatMap((path) => (jobIds[path] !== undefined ? [jobIds[path]] : []));
  /** Una trascrizione tra `paths` è ancora al lavoro. */
  const pendingFor = (paths: string[]) => idsIn(paths).some(working);
  /** Una trascrizione non riuscita blocca l'invio finché non la si toglie o riprova. */
  const failedFor = (paths: string[]) =>
    idsIn(paths).some((id) => jobs[id] && jobs[id].phase !== "done" && !["queued", "running"].includes(jobs[id].phase));

  /** I percorsi da mandare al nucleo: per l'audio, la sua trascrizione. */
  const toSend = (paths: string[]) =>
    paths.map((path) => (jobIds[path] !== undefined ? transcriptionRef(jobIds[path]) : path));

  /** I numeri dei lavori degli allegati tra `paths`, da passare a `forget`. */
  const idsOf = idsIn;

  return { add, remove, forget, retryOnCpu, pendingFor, failedFor, job, toSend, idsOf };
}

/** Come si presenta l'allegato di un file audio, accanto al nome. */
export function audioLabel(job: TranscriptionJob | null): string {
  if (!job || job.phase === "queued") return t("trascrizione in coda");
  if (job.phase === "running") {
    return job.totalSecs
      ? t("trascrizione {percent}%", { percent: jobPercent(job) })
      : t("trascrizione: {done}", { done: clock(job.doneSecs) });
  }
  if (job.phase === "done") {
    return job.chars > MAX_ATTACHMENT_CHARS
      ? t("trascritto; al modello arrivano i primi {max} caratteri su {chars}", {
          max: num(MAX_ATTACHMENT_CHARS),
          chars: num(job.chars),
        })
      : t("trascritto");
  }
  if (job.phase === "cancelled") return t("trascrizione interrotta");
  return t("trascrizione non riuscita");
}
