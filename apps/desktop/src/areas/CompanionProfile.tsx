import { useState, type ReactNode } from "react";
import { companionApi, EMPTY_PROFILE, type CompanionText, type Profile } from "../companion/api";
import { msg, t, tc } from "../i18n";

type TextField = Exclude<keyof Profile, "traits" | "examples" | "talkativeness" | "replyLength" | "emoji">;

/** I campi di testo della scheda, divisi per gruppo (ADR 0033, fase 4, punto E). */
const GROUPS: { title: string; fields: { key: TextField; label: string; placeholder: string; long?: boolean }[] }[] = [
  {
    title: msg("Chi è"),
    fields: [
      { key: "species", label: msg("Che cos'è"), placeholder: msg("una ragazza volpe, un robot, un pino…") },
      { key: "age", label: msg("Età apparente"), placeholder: msg("vent'anni, senza età…") },
      { key: "appearance", label: msg("Aspetto"), placeholder: msg("due righe: serve al modello per parlare di sé"), long: true },
      { key: "backstory", label: msg("Storia o provenienza"), placeholder: msg("da dove viene, che cosa ha vissuto"), long: true },
    ],
  },
  {
    title: msg("Carattere"),
    fields: [
      { key: "temperament", label: msg("Temperamento"), placeholder: msg("allegro, calmo, sarcastico, timido, tsundere…") },
      { key: "likes", label: msg("Ama"), placeholder: msg("i videogiochi, la neve, il caffè…") },
      { key: "dislikes", label: msg("Non sopporta"), placeholder: msg("il caldo, chi lascia le cose a metà…") },
      { key: "quirks", label: msg("Paure e manie"), placeholder: msg("ha paura dei tuoni, conta le cose a tre a tre…") },
    ],
  },
  {
    title: msg("Come parla"),
    fields: [
      { key: "register", label: msg("Registro"), placeholder: msg("formale, amichevole, scherzoso…") },
      { key: "catchphrases", label: msg("Modi di dire ed esclamazioni"), placeholder: msg("«Per tutti gli aghi!»") },
      { key: "language", label: msg("Risponde sempre in"), placeholder: msg("vuoto: nella tua lingua; per esempio giapponese") },
    ],
  },
  {
    title: msg("Il rapporto con te"),
    fields: [
      { key: "role", label: msg("Che ruolo ha"), placeholder: msg("amico, assistente, mentore, compagno di giochi…") },
      { key: "callsUser", label: msg("Come ti chiama"), placeholder: msg("per nome, «capo», «senpai»…") },
      { key: "closeness", label: msg("Quanto è affettuoso"), placeholder: msg("molto affettuoso, gentile ma distaccato…") },
    ],
  },
  {
    title: msg("Limiti suoi"),
    fields: [
      { key: "avoid", label: msg("Argomenti che evita"), placeholder: msg("politica, il suo passato…") },
      { key: "never", label: msg("Cose che non fa mai"), placeholder: msg("dire parolacce, prendere in giro…") },
    ],
  },
];

/**
 * La scheda del personaggio: campi facoltativi che diventano il prompt di
 * sistema, con l'anteprima del prompt, una prova e l'aiuto a compilarla.
 * Si salva con il resto dei testi del personaggio.
 */
export function ProfileEditor({
  id,
  text,
  onChange,
  children,
}: {
  id: string;
  text: CompanionText;
  onChange: (profile: Profile) => void;
  /** Il carattere in testo libero: sta dopo la scheda, prima di anteprima e prova. */
  children?: ReactNode;
}) {
  const profile: Profile = { ...EMPTY_PROFILE, ...(text.profile ?? {}) };
  const [description, setDescription] = useState("");
  const [question, setQuestion] = useState("");
  const [preview, setPreview] = useState<string | null>(null);
  const [answer, setAnswer] = useState<string | null>(null);
  const [working, setWorking] = useState<"fill" | "try" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [traitsDraft, setTraitsDraft] = useState<string | null>(null);

  const set = (patch: Partial<Profile>) => onChange({ ...profile, ...patch });

  const fill = async () => {
    setError(null);
    setWorking("fill");
    try {
      onChange(await companionApi.fillProfile(description));
      setTraitsDraft(null);
      setPreview(null);
    } catch (e) {
      setError(String(e));
    }
    setWorking(null);
  };

  const showPreview = async () => {
    setError(null);
    try {
      setPreview(await companionApi.promptPreview(id, { ...text, profile }));
    } catch (e) {
      setError(String(e));
    }
  };

  const tryIt = async () => {
    setError(null);
    setAnswer(null);
    setWorking("try");
    try {
      setAnswer(await companionApi.tryProfile(id, { ...text, profile }, question));
    } catch (e) {
      setError(String(e));
    }
    setWorking(null);
  };

  const setExample = (index: number, patch: Partial<Profile["examples"][number]>) =>
    set({ examples: profile.examples.map((e, i) => (i === index ? { ...e, ...patch } : e)) });

  return (
    <div className="companion-profile">
      <h3>{t("Scheda del personaggio")}</h3>
      <p className="dim note">
        {t(
          "Tutti i campi sono facoltativi: l'app li trasforma nel prompt di sistema del companion. Gli esempi di battute sono il modo più efficace per fissare uno stile.",
        )}
      </p>
      <div className="field">
        <label htmlFor="profile-describe">{t("Riempi da una descrizione")}</label>
        <div className="row">
          <input
            id="profile-describe"
            className="grow"
            value={description}
            maxLength={2000}
            placeholder={t("per esempio: una ragazza volpe un po' dispettosa che ama i videogiochi")}
            onChange={(e) => setDescription(e.target.value)}
          />
          <button className="btn" disabled={!description.trim() || working !== null} onClick={fill}>
            {working === "fill" ? t("Scrivo…") : t("Riempi")}
          </button>
        </div>
        <p className="dim note">
          {t("La scrive il modello del companion: rileggila prima di salvare. Sostituisce i campi della scheda.")}
        </p>
      </div>

      {GROUPS.map((group) => (
        <fieldset key={group.title} className="companion-profile-group">
          <legend>{t(group.title)}</legend>
          {group.fields.map((f) => (
            <div className="field" key={f.key}>
              <label htmlFor={`profile-${f.key}`}>{t(f.label)}</label>
              {f.long ? (
                <textarea
                  id={`profile-${f.key}`}
                  rows={2}
                  maxLength={600}
                  value={profile[f.key]}
                  placeholder={t(f.placeholder)}
                  onChange={(e) => set({ [f.key]: e.target.value } as Partial<Profile>)}
                />
              ) : (
                <input
                  id={`profile-${f.key}`}
                  maxLength={600}
                  value={profile[f.key]}
                  placeholder={t(f.placeholder)}
                  onChange={(e) => set({ [f.key]: e.target.value } as Partial<Profile>)}
                />
              )}
            </div>
          ))}
          {group.title === "Carattere" && (
            <div className="field">
              <label htmlFor="profile-traits">{t("Tratti (separati da virgole, fino a 8)")}</label>
              <input
                id="profile-traits"
                value={traitsDraft ?? profile.traits.join(", ")}
                placeholder={t("curioso, testardo, generoso")}
                onChange={(e) => {
                  const raw = e.target.value;
                  setTraitsDraft(raw);
                  set({
                    traits: raw
                      .split(",")
                      .map((s) => s.trim())
                      .filter(Boolean)
                      .slice(0, 8),
                  });
                }}
                onBlur={() => setTraitsDraft(null)}
              />
            </div>
          )}
          {group.title === "Come parla" && (
            <>
              <div className="field">
                <label htmlFor="profile-length">{t("Lunghezza delle risposte")}</label>
                <select id="profile-length" value={profile.replyLength} onChange={(e) => set({ replyLength: e.target.value })}>
                  <option value="">{t("Come capita")}</option>
                  <option value="short">{t("Brevi")}</option>
                  <option value="medium">{t("Medie")}</option>
                  <option value="long">{t("Lunghe")}</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="profile-emoji">{t("Emoji")}</label>
                <select id="profile-emoji" value={profile.emoji} onChange={(e) => set({ emoji: e.target.value })}>
                  <option value="">{t("Come capita")}</option>
                  <option value="never">{t("Mai")}</option>
                  <option value="sometimes">{t("Ogni tanto")}</option>
                  <option value="often">{t("Spesso")}</option>
                </select>
              </div>
              <div className="field">
                <label>{t("Esempi di battute")}</label>
                {profile.examples.map((example, i) => (
                  <div className="row" key={i}>
                    <input
                      className="grow"
                      aria-label={t("Tu dici")}
                      placeholder={t("Tu dici…")}
                      maxLength={600}
                      value={example.user}
                      onChange={(e) => setExample(i, { user: e.target.value })}
                    />
                    <input
                      className="grow"
                      aria-label={t("Lui risponde")}
                      placeholder={t("Risponde…")}
                      maxLength={600}
                      value={example.reply}
                      onChange={(e) => setExample(i, { reply: e.target.value })}
                    />
                    <button
                      className="btn-link"
                      onClick={() => set({ examples: profile.examples.filter((_, j) => j !== i) })}
                    >
                      {t("Togli")}
                    </button>
                  </div>
                ))}
                {profile.examples.length < 5 && (
                  <button className="btn" onClick={() => set({ examples: [...profile.examples, { user: "", reply: "" }] })}>
                    {t("Aggiungi un esempio")}
                  </button>
                )}
              </div>
            </>
          )}
        </fieldset>
      ))}

      <fieldset className="companion-profile-group">
        <legend>{t("Iniziativa propria")}</legend>
        <div className="field">
          <label htmlFor="profile-talk">{t("Quanto è chiacchierone")}</label>
          <select id="profile-talk" value={profile.talkativeness} onChange={(e) => set({ talkativeness: Number(e.target.value) })}>
            <option value={-1}>{t("Timido: parla da solo un gradino meno spesso")}</option>
            <option value={0}>{t("Normale")}</option>
            <option value={1}>{t("Chiacchierone: un gradino più spesso")}</option>
          </select>
        </div>
        <div className="field">
          <label htmlFor="profile-topics">{t("Di che cosa gli piace parlare da solo")}</label>
          <input
            id="profile-topics"
            maxLength={600}
            value={profile.favoriteTopics}
            placeholder={t("curiosità sulla natura, i tuoi progetti…")}
            onChange={(e) => set({ favoriteTopics: e.target.value })}
          />
        </div>
      </fieldset>

      {children}

      <div className="row">
        <button className="btn" onClick={showPreview}>
          {t("Mostra il prompt che ne esce")}
        </button>
      </div>
      {preview !== null && <pre className="tool-preview">{preview}</pre>}

      <div className="field">
        <label htmlFor="profile-question">{t("Prova")}</label>
        <div className="row">
          <input
            id="profile-question"
            className="grow"
            value={question}
            placeholder={t("Una domanda di prova (vuoto: «Raccontami qualcosa di te»)")}
            onChange={(e) => setQuestion(e.target.value)}
          />
          <button className="btn" disabled={working !== null} onClick={tryIt}>
            {working === "try" ? t("Aspetto la risposta…") : t("Prova")}
          </button>
        </div>
        <p className="dim note">
          {t("Chiede al modello del companion con la scheda non ancora salvata, senza toccare la sua conversazione.")}
        </p>
      </div>
      {answer !== null && <p className="companion-try pre">{answer}</p>}
      {error && (
        <p className="error pre" role="alert">
          {tc(error)}
        </p>
      )}
    </div>
  );
}
