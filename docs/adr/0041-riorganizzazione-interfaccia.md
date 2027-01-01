# 0041 — Riorganizzazione dell'interfaccia a gruppi, colonne parallele e `InfoTip`

- **Data:** 2026-12-16
- **Stato:** Realizzata

## Contesto

Con la crescita delle funzioni (chat, confronto, agenti, pianificazioni, trascrizione, sintesi vocale, immagini e video, companion, memoria, RAG, MCP, skill, plugin), l'interfaccia accumulava:

- 9 pagine piatte nella barra laterale e 17 sezioni impilate verticalmente in **Impostazioni**;
- funzioni affini divise in aree distanti (audio/voce su 3 pagine, motori e download su 4 pagine, memoria su 2 pagine);
- pagine limitate a una singola colonna centrata da `940px` con lungo scroll verticale e molti paragrafi esplicativi fissi.

## Decisione

1. **Sidebar a 4 gruppi collassabili e comprimibile a rail a icone:**
   - **Conversa:** Chat · Confronto
   - **Assistenti:** Agenti · Companion
   - **Studio creativo:** Audio & Voce · Immagini e video
   - **Sistema:** Modelli e motori · Conoscenza e estensioni · Impostazioni
   - Sia la barra intera sia i singoli gruppi si comprimono e ricordano lo stato; la barra VRAM/RAM si compatta in modalità rail.
2. **Layout a colonne parallele a piena larghezza e adattivo:**
   - Sistema `.workspace` / `.pane` a 2–3 colonne parallele con CSS Grid e `@container` queries per adattarsi a monitor desktop e laptop, limitando lo scroll all'interno di elenchi lunghi (chat, galleria, liste modelli).
   - Le schede non aperte restano caricate on-demand (`React.lazy`) per minimizzare uso di RAM e polling.
3. **Riduzione del testo visibile tramite `InfoTip` (`ⓘ`):**
   - Le spiegazioni estese passano in toggletip `ⓘ` accessibili (hover, focus, clic, `Esc`), affiancate da controlli compatti (`.switch-row`, `.field-inline`).
4. **Riorganizzazione funzionale:**
   - **Chat:** strumenti, cartelle concesse, MCP, coda di riserva cloud personalizzata e parametri/prompt nella colonna destra collassabile; selettore del modello integrato nel dock del composer centrato.
   - **Audio & Voce:** unisce Trascrizione e Sintesi vocale in 2 sottotab lazy a 2 colonne, con collegamento diretto a *Modelli e motori → Audio e voci*.
   - **Immagini e video:** solo creazione/modifica a sinistra e coda/galleria a destra, con collegamento diretto a *Modelli e motori → Immagini e video*.
   - **Modelli e motori:** hub unico con 3 tab lazy (`LLM`, `Audio e voci`, `Immagini e video`), stato di installazione `llama.cpp` persistente tra i cambi pagina e deduplicazione delle cartelle.
   - **Conoscenza e estensioni:** estrae da Impostazioni *Conoscenza* (Memoria generale e dei Companion, Documenti RAG, Cartelle concesse) ed *Estensioni* (MCP, Skill, Plugin).
   - **Impostazioni:** snellita a 6 card di sistema in griglia `3×2` (incluso l'interruttore di avvio automatico con il sistema nell'area di notifica).
5. **Companion e Linux/GTK:**
   - Selezione di qualsiasi modello locale della libreria con **caricamento automatico** all'invio (`Core::companion_send`), accesso rapido ai parametri del modello e avvio all'accensione del PC in tray.
   - Su Linux/GTK `window.show()` precede `set_always_on_top(true)` e `set_ignore_cursor_events(true)` per evitare il panic di `tao` su finestre non ancora realizzate e mantenere il companion sopra le altre finestre.

## Conseguenze

- Navigazione coerente per funzione, meno scroll verticale e nessun testo duplicato.
- Tutte le 136 prove automatiche, il controllo `check:i18n` (IT/EN) e il controllo contrasti WCAG restano verdi.
