//! La scheda del personaggio (ADR 0033, fase 4, punto E): campi facoltativi
//! che l'app trasforma nel prompt di sistema, accanto al carattere libero.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Un campo di testo della scheda, al massimo.
const MAX_FIELD_CHARS: usize = 600;
/// Tutta la scheda, al massimo (come il carattere libero).
const MAX_PROFILE_CHARS: usize = 8000;
const MAX_TRAITS: usize = 8;
const MAX_EXAMPLES: usize = 5;

/// Uno scambio di prova: il modo più efficace per fissare uno stile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Example {
    pub user: String,
    pub reply: String,
}

/// La scheda del personaggio. Tutti i campi sono facoltativi.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    // Chi è
    pub age: String,
    /// Che cos'è: persona, creatura, robot…
    pub species: String,
    pub appearance: String,
    pub backstory: String,
    // Carattere
    pub temperament: String,
    pub traits: Vec<String>,
    pub likes: String,
    pub dislikes: String,
    /// Paure e manie.
    pub quirks: String,
    // Come parla
    /// Registro: formale, amichevole, scherzoso…
    pub register: String,
    /// `short`, `medium`, `long`; vuoto = come capita.
    pub reply_length: String,
    pub catchphrases: String,
    /// `never`, `sometimes`, `often`; vuoto = come capita.
    pub emoji: String,
    /// La lingua in cui risponde sempre (vuoto = quella dell'utente).
    pub language: String,
    pub examples: Vec<Example>,
    // Il rapporto con te
    pub role: String,
    pub calls_user: String,
    /// Quanto è affettuoso o distaccato.
    pub closeness: String,
    // Limiti suoi
    pub avoid: String,
    pub never: String,
    // Iniziativa propria
    /// -1 timido, 0 normale, +1 chiacchierone: sposta la frequenza di un gradino.
    pub talkativeness: i32,
    pub favorite_topics: String,
}

impl Profile {
    fn texts(&self) -> Vec<&str> {
        let mut out = vec![
            self.age.as_str(),
            &self.species,
            &self.appearance,
            &self.backstory,
            &self.temperament,
            &self.likes,
            &self.dislikes,
            &self.quirks,
            &self.register,
            &self.reply_length,
            &self.catchphrases,
            &self.emoji,
            &self.language,
            &self.role,
            &self.calls_user,
            &self.closeness,
            &self.avoid,
            &self.never,
            &self.favorite_topics,
        ];
        out.extend(self.traits.iter().map(String::as_str));
        for e in &self.examples {
            out.push(&e.user);
            out.push(&e.reply);
        }
        out
    }

    /// La scheda è vuota: vale solo il carattere libero.
    pub fn is_empty(&self) -> bool {
        self.talkativeness == 0 && self.texts().iter().all(|t| t.trim().is_empty())
    }

    pub fn validate(&self) -> Result<()> {
        if self.traits.len() > MAX_TRAITS {
            return Err(Error::msg("Al massimo 8 tratti nella scheda."));
        }
        if self.examples.len() > MAX_EXAMPLES {
            return Err(Error::msg("Al massimo 5 esempi di battute."));
        }
        if !(-1..=1).contains(&self.talkativeness) {
            return Err(Error::msg("Quanto è chiacchierone va da -1 a 1."));
        }
        let texts = self.texts();
        if texts.iter().any(|t| t.chars().count() > MAX_FIELD_CHARS) {
            return Err(Error::msg(
                "Un campo della scheda è troppo lungo: al massimo 600 caratteri.",
            ));
        }
        if texts.iter().map(|t| t.chars().count()).sum::<usize>() > MAX_PROFILE_CHARS {
            return Err(Error::msg(
                "La scheda è troppo lunga: al massimo 8000 caratteri in tutto.",
            ));
        }
        Ok(())
    }

    /// Ripulisce gli spazi e toglie tratti ed esempi vuoti.
    pub fn normalized(mut self) -> Self {
        let trim = |s: &mut String| *s = s.trim().to_string();
        for s in [
            &mut self.age,
            &mut self.species,
            &mut self.appearance,
            &mut self.backstory,
            &mut self.temperament,
            &mut self.likes,
            &mut self.dislikes,
            &mut self.quirks,
            &mut self.register,
            &mut self.reply_length,
            &mut self.catchphrases,
            &mut self.emoji,
            &mut self.language,
            &mut self.role,
            &mut self.calls_user,
            &mut self.closeness,
            &mut self.avoid,
            &mut self.never,
            &mut self.favorite_topics,
        ] {
            trim(s);
        }
        self.traits.iter_mut().for_each(trim);
        self.traits.retain(|t| !t.is_empty());
        for e in &mut self.examples {
            trim(&mut e.user);
            trim(&mut e.reply);
        }
        self.examples
            .retain(|e| !e.user.is_empty() || !e.reply.is_empty());
        self
    }

    /// La scheda come testo per il prompt di sistema. `name` è il nome del
    /// personaggio.
    pub fn prompt(&self, name: &str, english: bool) -> String {
        let mut lines: Vec<String> = Vec::new();
        let mut add = |it: &str, en: &str, value: &str| {
            if !value.trim().is_empty() {
                lines.push(format!(
                    "- {}: {}",
                    if english { en } else { it },
                    value.trim()
                ));
            }
        };
        add("Età apparente", "Apparent age", &self.age);
        add("Che cosa sei", "What you are", &self.species);
        add("Aspetto", "Appearance", &self.appearance);
        add("Storia", "Background", &self.backstory);
        add("Temperamento", "Temperament", &self.temperament);
        add("Tratti", "Traits", &self.traits.join(", "));
        add("Ami", "You love", &self.likes);
        add("Non sopporti", "You can't stand", &self.dislikes);
        add("Paure e manie", "Fears and quirks", &self.quirks);
        add("Registro", "Register", &self.register);
        let length = match (self.reply_length.as_str(), english) {
            ("short", false) => "brevi, una o due frasi",
            ("short", true) => "short, one or two sentences",
            ("medium", false) => "di media lunghezza",
            ("medium", true) => "medium length",
            ("long", false) => "lunghe e ricche quando serve",
            ("long", true) => "long and rich when useful",
            _ => "",
        };
        add("Risposte", "Replies", length);
        add(
            "Modi di dire tipici",
            "Typical expressions",
            &self.catchphrases,
        );
        let emoji = match (self.emoji.as_str(), english) {
            ("never", false) => "mai",
            ("never", true) => "never",
            ("sometimes", false) => "ogni tanto",
            ("sometimes", true) => "sometimes",
            ("often", false) => "spesso",
            ("often", true) => "often",
            _ => "",
        };
        add("Emoji", "Emoji", emoji);
        add(
            "Il tuo ruolo per l'utente",
            "Your role for the user",
            &self.role,
        );
        add("Chiami l'utente", "You call the user", &self.calls_user);
        add(
            "Quanto sei affettuoso",
            "How affectionate you are",
            &self.closeness,
        );
        add("Argomenti che eviti", "Topics you avoid", &self.avoid);
        add("Cose che non fai mai", "Things you never do", &self.never);
        add(
            "Di che cosa ti piace parlare da solo",
            "What you like to bring up on your own",
            &self.favorite_topics,
        );
        let mut out = String::new();
        if !lines.is_empty() {
            out.push_str(&if english {
                format!("Your character sheet ({name}):\n")
            } else {
                format!("La tua scheda ({name}):\n")
            });
            out.push_str(&lines.join("\n"));
        }
        if !self.language.trim().is_empty() {
            out.push_str(&if english {
                format!(
                    "\n\nAlways answer in {}, whatever language the user writes in.",
                    self.language.trim()
                )
            } else {
                format!(
                    "\n\nRispondi sempre in {}, in qualunque lingua scriva l'utente.",
                    self.language.trim()
                )
            });
        }
        let examples: Vec<String> = self
            .examples
            .iter()
            .filter(|e| !e.reply.is_empty())
            .map(|e| {
                if english {
                    format!("User: {}\n{name}: {}", e.user, e.reply)
                } else {
                    format!("Utente: {}\n{name}: {}", e.user, e.reply)
                }
            })
            .collect();
        if !examples.is_empty() {
            out.push_str(if english {
                "\n\nExamples of how you talk (style only, not things that happened):\n"
            } else {
                "\n\nEsempi di come parli (solo lo stile, non cose successe):\n"
            });
            out.push_str(&examples.join("\n\n"));
        }
        if !self.avoid.trim().is_empty() || !self.never.trim().is_empty() {
            out.push_str(if english {
                "\n\nYour own limits add to the app's rules, they never replace them."
            } else {
                "\n\nI tuoi limiti si aggiungono alle regole dell'app, non le sostituiscono mai."
            });
        }
        out.trim().to_string()
    }
}

/// Le istruzioni per «Riempi da una descrizione»: il modello risponde con
/// la scheda in JSON.
pub fn fill_prompt(english: bool) -> String {
    let fields = "age, species, appearance, backstory, temperament, traits (array of strings), likes, \
        dislikes, quirks, register, replyLength (\"short\" | \"medium\" | \"long\"), catchphrases, \
        emoji (\"never\" | \"sometimes\" | \"often\"), language (empty unless the description asks \
        for a language), examples (array of {\"user\", \"reply\"}, two or three), role, callsUser, \
        closeness, avoid, never, talkativeness (-1 shy, 0, 1 chatty), favoriteTopics";
    if english {
        format!(
            "You write character sheets for a desktop companion. From the user's short \
             description, invent a coherent, vivid character and answer ONLY with a JSON object \
             with these fields (all strings unless noted, short and concrete, written in \
             English): {fields}."
        )
    } else {
        format!(
            "Scrivi schede di personaggi per un companion sul desktop. Dalla breve descrizione \
             dell'utente inventa un personaggio coerente e vivace e rispondi SOLO con un oggetto \
             JSON con questi campi (tutti testo salvo dove indicato, brevi e concreti, scritti in \
             italiano): {fields}."
        )
    }
}

/// Legge la scheda scritta dal modello: il primo oggetto JSON della risposta.
pub fn parse_filled(reply: &str) -> Result<Profile> {
    let start = reply.find('{');
    let end = reply.rfind('}');
    let (Some(start), Some(end)) = (start, end) else {
        return Err(Error::msg(
            "Il modello non ha scritto una scheda valida: riprova o compilala a mano.",
        ));
    };
    if end < start {
        return Err(Error::msg(
            "Il modello non ha scritto una scheda valida: riprova o compilala a mano.",
        ));
    }
    let mut value: serde_json::Value = serde_json::from_str(&reply[start..=end]).map_err(|_| {
        Error::msg("Il modello non ha scritto una scheda valida: riprova o compilala a mano.")
    })?;
    // Un modello piccolo scrive a volte numeri come testo, o tratti come una frase.
    if let Some(obj) = value.as_object_mut() {
        if let Some(t) = obj.get("talkativeness").cloned() {
            let n = t
                .as_i64()
                .or_else(|| t.as_str().and_then(|s| s.trim().parse().ok()))
                .unwrap_or(0)
                .clamp(-1, 1);
            obj.insert("talkativeness".into(), n.into());
        }
        if let Some(serde_json::Value::String(s)) = obj.get("traits").cloned() {
            let list: Vec<serde_json::Value> =
                s.split([',', ';']).map(|t| t.trim().into()).collect();
            obj.insert("traits".into(), list.into());
        }
        for (_, v) in obj.iter_mut() {
            if v.is_null() {
                *v = serde_json::Value::String(String::new());
            }
        }
    }
    let mut profile: Profile = serde_json::from_value(value).map_err(|_| {
        Error::msg("Il modello non ha scritto una scheda valida: riprova o compilala a mano.")
    })?;
    profile.traits.truncate(MAX_TRAITS);
    profile.examples.truncate(MAX_EXAMPLES);
    let mut profile = profile.normalized();
    let cut_n = |s: &mut String, max: usize| {
        if s.chars().count() > max {
            *s = s.chars().take(max).collect();
        }
    };
    for s in [
        &mut profile.species,
        &mut profile.role,
        &mut profile.temperament,
    ] {
        cut_n(s, MAX_SHORT_CHARS);
    }
    for t in &mut profile.traits {
        cut_n(t, MAX_TRAIT_CHARS);
    }
    for s in [
        &mut profile.appearance,
        &mut profile.backstory,
        &mut profile.likes,
        &mut profile.dislikes,
        &mut profile.quirks,
        &mut profile.catchphrases,
        &mut profile.favorite_topics,
        &mut profile.avoid,
        &mut profile.never,
    ] {
        cut_n(s, MAX_FIELD_CHARS);
    }
    for ex in &mut profile.examples {
        cut_n(&mut ex.user, MAX_FIELD_CHARS);
        cut_n(&mut ex.reply, MAX_FIELD_CHARS);
    }
    let mut profile = profile.normalized();
    profile.validate()?;
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_scheda_vuota_non_scrive_niente() {
        let p = Profile::default();
        assert!(p.is_empty());
        assert_eq!(p.prompt("Neve", false), "");
    }

    #[test]
    fn la_scheda_diventa_prompt() {
        let p = Profile {
            species: "volpe".into(),
            traits: vec!["dispettosa".into(), "curiosa".into()],
            reply_length: "short".into(),
            language: "giapponese".into(),
            examples: vec![Example {
                user: "Ciao".into(),
                reply: "Konnichiwa~".into(),
            }],
            never: "parolacce".into(),
            ..Default::default()
        };
        let text = p.prompt("Kitsu", false);
        assert!(text.contains("- Che cosa sei: volpe"));
        assert!(text.contains("- Tratti: dispettosa, curiosa"));
        assert!(text.contains("brevi"));
        assert!(text.contains("Rispondi sempre in giapponese"));
        assert!(text.contains("Kitsu: Konnichiwa~"));
        assert!(text.contains("non le sostituiscono"));
        assert!(p.validate().is_ok());
    }

    #[test]
    fn i_limiti_della_scheda() {
        let p = Profile {
            backstory: "x".repeat(MAX_FIELD_CHARS + 1),
            ..Default::default()
        };
        assert!(p.validate().is_err());
        let p = Profile {
            talkativeness: 2,
            ..Default::default()
        };
        assert!(p.validate().is_err());
    }

    #[test]
    fn la_scheda_scritta_dal_modello() {
        let reply = "Ecco:\n```json\n{\"species\": \"volpe\", \"traits\": \"dispettosa, golosa\", \
                     \"talkativeness\": \"1\", \"language\": null, \"examples\": [{\"user\": \"Ciao\", \"reply\": \"Ehi!\"}]}\n```";
        let p = parse_filled(reply).unwrap();
        assert_eq!(p.species, "volpe");
        assert_eq!(p.traits, vec!["dispettosa", "golosa"]);
        assert_eq!(p.talkativeness, 1);
        assert_eq!(p.examples.len(), 1);
        assert!(parse_filled("niente").is_err());
    }
}
