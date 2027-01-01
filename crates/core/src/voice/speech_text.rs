//! Dal Markdown di una risposta al testo da leggere ad alta voce (ADR 0032):
//! blocchi di codice, tabelle e formule si saltano e si annunciano, link e
//! immagini si leggono per nome. Poi il testo si divide in frasi, anche mentre
//! la risposta sta ancora arrivando.

/// La lingua in cui si legge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechLanguage {
    It,
    En,
}

impl SpeechLanguage {
    pub fn code(self) -> &'static str {
        match self {
            Self::It => "it",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.get(..2)?.to_ascii_lowercase().as_str() {
            "it" => Some(Self::It),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    fn code_block(self) -> &'static str {
        match self {
            Self::It => "Segue un blocco di codice.",
            Self::En => "A code block follows.",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Self::It => "Segue una tabella.",
            Self::En => "A table follows.",
        }
    }

    fn formula(self) -> &'static str {
        match self {
            Self::It => "Segue una formula.",
            Self::En => "A formula follows.",
        }
    }

    fn inline_formula(self) -> &'static str {
        match self {
            Self::It => "una formula",
            Self::En => "a formula",
        }
    }

    fn image(self) -> &'static str {
        match self {
            Self::It => "immagine",
            Self::En => "image",
        }
    }
}

/// Il testo da leggere di un Markdown, un paragrafo per riga. Una riga non
/// ancora finita (l'ultima, senza a capo, mentre la risposta arriva) resta
/// com'è, senza il punto che chiude le righe complete.
pub fn to_speech(markdown: &str, language: SpeechLanguage) -> String {
    let markdown = strip_think(markdown);
    let mut out = String::new();
    let mut fence: Option<String> = None;
    let mut math = false;
    let mut in_table = false;
    let lines: Vec<&str> = markdown.split('\n').collect();
    let last = lines.len().saturating_sub(1);
    for (index, raw) in lines.iter().enumerate() {
        let complete = index < last;
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        // Blocchi di codice: si annunciano all'apertura, il contenuto si salta.
        if let Some(marker) = &fence {
            if trimmed.starts_with(marker.as_str()) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = fence_marker(trimmed) {
            fence = Some(marker);
            push_line(&mut out, language.code_block(), true);
            continue;
        }
        // Formule su più righe: `$$ … $$` o `\[ … \]`.
        if math {
            if trimmed.ends_with("$$") || trimmed.ends_with("\\]") {
                math = false;
            }
            continue;
        }
        if trimmed.starts_with("$$") || trimmed.starts_with("\\[") {
            let one_line =
                trimmed.len() > 2 && (trimmed[2..].contains("$$") || trimmed[2..].contains("\\]"));
            math = !one_line;
            push_line(&mut out, language.formula(), true);
            continue;
        }
        // Tabelle: righe che iniziano con `|`, annunciate una volta.
        if trimmed.starts_with('|') {
            if !in_table {
                in_table = true;
                push_line(&mut out, language.table(), true);
            }
            continue;
        }
        in_table = false;
        if trimmed.is_empty() || is_rule(trimmed) {
            continue;
        }
        let text = inline(strip_block_markers(trimmed), language);
        let text = text.trim();
        if !text.is_empty() {
            push_line(&mut out, text, complete);
        }
    }
    out
}

/// Aggiunge una riga; quelle complete finiscono con un segno di fine frase,
/// così la lettura fa una pausa (un titolo o una voce di elenco).
fn push_line(out: &mut String, text: &str, complete: bool) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(text);
    if complete && !text.ends_with(['.', '!', '?', '…', ':', ';']) {
        out.push('.');
    }
}

/// Il ragionamento che qualche modello lascia nel testo non si legge.
fn strip_think(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn fence_marker(line: &str) -> Option<String> {
    for marker in ["```", "~~~"] {
        if line.starts_with(marker) {
            let count = line
                .chars()
                .take_while(|&c| c == marker.as_bytes()[0] as char)
                .count();
            return Some(marker.chars().next().unwrap().to_string().repeat(count));
        }
    }
    None
}

fn is_rule(line: &str) -> bool {
    let chars: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    chars.len() >= 3
        && (chars.iter().all(|&c| c == '-')
            || chars.iter().all(|&c| c == '*')
            || chars.iter().all(|&c| c == '_'))
}

/// Toglie i segni di titoli, citazioni ed elenchi all'inizio della riga.
fn strip_block_markers(line: &str) -> &str {
    let mut line = line;
    loop {
        let before = line;
        line = line.trim_start_matches('>').trim_start();
        line = line.trim_start_matches('#').trim_start();
        for bullet in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
            if let Some(rest) = line.strip_prefix(bullet) {
                line = rest;
            }
        }
        // Elenchi numerati: "1. " o "1) ".
        let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0
            && digits <= 3
            && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "))
        {
            line = line[digits + 2..].trim_start();
        }
        if line == before {
            return line;
        }
    }
}

/// Link, immagini, formule, codice in linea, enfasi e tag HTML dentro una riga.
fn inline(line: &str, language: SpeechLanguage) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // Immagine `![alt](url)` e link `[testo](url)`.
        if (c == '!' && chars.get(i + 1) == Some(&'[')) || c == '[' {
            let image = c == '!';
            let open = if image { i + 1 } else { i };
            if let Some((label, end)) = link_at(&chars, open) {
                if image {
                    out.push_str(language.image());
                    if !label.trim().is_empty() {
                        out.push_str(": ");
                        out.push_str(label.trim());
                    }
                } else {
                    out.push_str(&inline(&label, language));
                }
                i = end;
                continue;
            }
        }
        // Formula in linea `$…$` (non un prezzo: niente spazio dopo il primo `$`).
        if c == '$'
            && chars
                .get(i + 1)
                .is_some_and(|n| !n.is_whitespace() && *n != '$')
            && let Some(close) = (i + 1..chars.len()).find(|&j| chars[j] == '$')
            && !chars[close - 1].is_whitespace()
            && !chars.get(close + 1).is_some_and(|n| n.is_ascii_digit())
        {
            out.push_str(language.inline_formula());
            i = close + 1;
            continue;
        }
        if c == '\\'
            && chars.get(i + 1) == Some(&'(')
            && let Some(close) = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '\\' && chars[j + 1] == ')')
        {
            out.push_str(language.inline_formula());
            i = close + 2;
            continue;
        }
        // Codice in linea: se ne legge il contenuto, senza gli apici.
        if c == '`' {
            i += 1;
            continue;
        }
        // Tag HTML (`<br>`, `<sup>`): si saltano.
        if c == '<'
            && chars
                .get(i + 1)
                .is_some_and(|n| n.is_ascii_alphabetic() || *n == '/')
            && let Some(close) = (i + 1..chars.len()).find(|&j| chars[j] == '>')
        {
            out.push(' ');
            i = close + 1;
            continue;
        }
        // Indirizzi scritti per intero: si legge solo il nome del sito.
        if (c == 'h' || c == 'w')
            && let Some((host, end)) = bare_url(&chars, i)
        {
            out.push_str(&host);
            i = end;
            continue;
        }
        // Enfasi: `**`, `__`, `~~`, `*`, `_` tra parole.
        if c == '*' || c == '~' {
            i += 1;
            continue;
        }
        if c == '_' {
            let inside_word = i > 0
                && chars[i - 1].is_alphanumeric()
                && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
            if !inside_word {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    collapse_spaces(&out)
}

/// `[testo](url)` che inizia a `open` (la parentesi quadra): il testo e dove finisce.
fn link_at(chars: &[char], open: usize) -> Option<(String, usize)> {
    let mut depth = 0;
    let mut close = None;
    for (j, &c) in chars.iter().enumerate().skip(open) {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..chars.len()).find(|&j| chars[j] == ')')?;
    Some((chars[open + 1..close].iter().collect(), end + 1))
}

/// Un indirizzo `http(s)://…` o `www.…` che inizia a `start`: il nome del sito.
fn bare_url(chars: &[char], start: usize) -> Option<(String, usize)> {
    if start > 0 && chars[start - 1].is_alphanumeric() {
        return None;
    }
    let rest: String = chars[start..].iter().take(8).collect();
    let skip = if rest.starts_with("https://") {
        8
    } else if rest.starts_with("http://") {
        7
    } else if rest.starts_with("www.") {
        0
    } else {
        return None;
    };
    let end = (start..chars.len())
        .find(|&j| chars[j].is_whitespace() || matches!(chars[j], ')' | '>' | '"'))
        .unwrap_or(chars.len());
    let url: String = chars[start + skip..end].iter().collect();
    let raw_host = url.split(['/', '?', '#']).next().unwrap_or_default();
    let host_only = url.len() == raw_host.len();
    let host = raw_host.strip_prefix("www.").unwrap_or(raw_host);
    // Il punto finale di una frase non fa parte dell'indirizzo.
    let (host, end) = match host.strip_suffix(['.', ',', ';', ':']) {
        Some(h) if host_only => (h, end - 1),
        _ => (host, end),
    };
    (!host.is_empty()).then(|| (host.to_string(), end))
}

fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() && !matches!(c, '.' | ',' | ';' | ':' | '!' | '?') {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

// ── Frasi ────────────────────────────────────────────────────────────────

/// Abbreviazioni dopo cui il punto non chiude la frase.
const ABBREVIATIONS: &[&str] = &[
    "es", "ecc", "sig", "sigg", "dott", "prof", "ing", "avv", "pag", "cap", "art", "n", "nr", "vs",
    "e.g", "i.e", "etc", "mr", "mrs", "ms", "dr", "st", "no", "fig", "p.es", "cfr",
];

/// Una frase più lunga di così si spezza a una virgola: la voce parte prima.
const LONG_SENTENCE: usize = 220;

/// Divide `text` (già pronto da leggere) dalla posizione `from` (in byte) in
/// frasi complete. Con `finished` anche l'ultimo pezzo è una frase. Restituisce
/// le frasi e da dove ripartire la volta dopo.
pub fn sentences(text: &str, from: usize, finished: bool) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut start = from.min(text.len());
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    loop {
        let rest = &text[start..];
        let Some(len) = sentence_end(rest) else { break };
        let sentence = rest[..len].trim();
        if has_words(sentence) {
            out.push(sentence.to_string());
        }
        start += len;
    }
    if finished {
        let sentence = text[start..].trim();
        if has_words(sentence) {
            out.push(sentence.to_string());
        }
        start = text.len();
    }
    (out, start)
}

/// Dove finisce la prima frase completa di `text` (in byte), se c'è: un segno
/// di fine frase seguito da uno spazio, o un a capo.
fn sentence_end(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    let mut comma = None;
    while let Some((i, c)) = chars.next() {
        if c == '\n' {
            return Some(i + 1);
        }
        if matches!(c, ',' | ';' | ':') && i >= LONG_SENTENCE / 2 {
            comma = Some(i + c.len_utf8());
        }
        if matches!(c, '.' | '!' | '?' | '…') {
            // Più segni di fila ("?!", "...") contano come uno.
            let mut end = i + c.len_utf8();
            while let Some(&(j, n)) = chars.peek() {
                if matches!(n, '.' | '!' | '?' | '…' | '"' | '»' | ')' | '\'') {
                    end = j + n.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            match chars.peek() {
                Some(&(_, n)) if n.is_whitespace() => {
                    if c == '.' && is_abbreviation(&text[..i]) {
                        continue;
                    }
                    return Some(end);
                }
                _ => continue,
            }
        }
        if i >= LONG_SENTENCE
            && let Some(comma) = comma
        {
            return Some(comma);
        }
    }
    None
}

fn is_abbreviation(before: &str) -> bool {
    let word = before
        .rsplit(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    // Un numero seguito dal punto ("3.") chiude la frase solo se non è un elenco.
    ABBREVIATIONS.contains(&word.as_str())
        || (word.chars().count() == 1 && word.chars().all(char::is_alphabetic))
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

// ── Lingua ───────────────────────────────────────────────────────────────

const ITALIAN: &[&str] = &[
    "il", "lo", "la", "gli", "le", "di", "che", "è", "e", "un", "una", "per", "non", "sono", "con",
    "del", "della", "nel", "nella", "questo", "questa", "come", "anche", "più", "ma", "se", "ci",
    "si", "al", "alla", "dei", "delle", "puoi", "ecco",
];
const ENGLISH: &[&str] = &[
    "the", "is", "are", "and", "of", "to", "in", "that", "it", "for", "with", "you", "this", "on",
    "be", "can", "as", "an", "or", "not", "your", "here", "if", "by", "from", "have",
];

/// Quante parole servono per decidere la lingua prima della fine.
pub const WORDS_TO_GUESS: usize = 12;

/// La lingua del testo, dalle parole più comuni; `None` se non si capisce.
pub fn guess_language(text: &str) -> Option<SpeechLanguage> {
    let (mut it, mut en) = (0, 0);
    for word in text
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .filter(|w| !w.is_empty())
    {
        let word = word.to_lowercase();
        let word = word.rsplit('\'').next().unwrap_or_default();
        if ITALIAN.contains(&word) {
            it += 1;
        }
        if ENGLISH.contains(&word) {
            en += 1;
        }
    }
    match it.cmp(&en) {
        std::cmp::Ordering::Greater => Some(SpeechLanguage::It),
        std::cmp::Ordering::Less => Some(SpeechLanguage::En),
        std::cmp::Ordering::Equal => None,
    }
}

pub fn word_count(text: &str) -> usize {
    text.split_whitespace().filter(|w| has_words(w)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use SpeechLanguage::*;

    #[test]
    fn markdown_letto_come_testo() {
        let md = "# Titolo\n\nEcco **due** punti:\n\n- primo\n- [link](https://a.it) e `codice`\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nFine con ![grafico](x.png).\n";
        let text = to_speech(md, It);
        assert_eq!(
            text,
            "Titolo.\nEcco due punti:\nprimo.\nlink e codice.\nSegue un blocco di codice.\nSegue una tabella.\nFine con immagine: grafico."
        );
        assert!(to_speech("```\ncodice", En).starts_with("A code block follows."));
        assert_eq!(
            to_speech("La formula $e=mc^2$ costa $5 e \\(x\\).\n", It),
            "La formula una formula costa $5 e una formula."
        );
        assert_eq!(
            to_speech("$$\nx^2\n$$\nDopo.\n", It),
            "Segue una formula.\nDopo."
        );
        assert_eq!(
            to_speech(
                "Vedi https://www.example.com/pagina?x=1 o snake_case.\n",
                It
            ),
            "Vedi example.com o snake_case."
        );
        assert_eq!(to_speech("<think>tra me</think>Ciao", It), "Ciao");
        // Una riga a metà non prende il punto.
        assert_eq!(to_speech("1. Primo\n2. Sec", It), "Primo.\nSec");
    }

    #[test]
    fn frasi_mentre_arriva_la_risposta() {
        let (first, at) = sentences("Ciao a tutti. Oggi parliamo di", 0, false);
        assert_eq!(first, ["Ciao a tutti."]);
        let text = "Ciao a tutti. Oggi parliamo di es. Rust e Go! Va bene?";
        let (next, at) = sentences(text, at, false);
        assert_eq!(next, ["Oggi parliamo di es. Rust e Go!"]);
        let (last, at) = sentences(text, at, true);
        assert_eq!(last, ["Va bene?"]);
        assert_eq!(at, text.len());
        // Numeri con il punto e righe come frasi.
        let (all, _) = sentences("Costa 3.50 euro\nSecondo punto.", 0, true);
        assert_eq!(all, ["Costa 3.50 euro", "Secondo punto."]);
        // Una frase lunghissima si spezza a una virgola.
        let long = format!("{}, {}", "parola ".repeat(20), "altra ".repeat(30));
        let (parts, _) = sentences(&long, 0, false);
        assert_eq!(parts.len(), 1);
        assert!(parts[0].ends_with(','));
    }

    #[test]
    fn lingua_dal_testo() {
        assert_eq!(guess_language("Questo è un esempio per la prova"), Some(It));
        assert_eq!(guess_language("This is an example for the test"), Some(En));
        assert_eq!(guess_language("Rust Go"), None);
        assert_eq!(guess_language("L'esempio dell'utente"), None);
    }
}
