import type { TranscriptionJob } from "./api";

/** Secondi come 1:02:03 o 2:03. */
export function clock(secs: number): string {
  const total = Math.max(0, Math.round(secs));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** Quanto di un lavoro è fatto, in percentuale (0 se la durata non si conosce). */
export function jobPercent(job: TranscriptionJob): number {
  if (job.phase === "done") return 100;
  return job.totalSecs ? Math.min(100, Math.round((job.doneSecs / job.totalSecs) * 100)) : 0;
}
