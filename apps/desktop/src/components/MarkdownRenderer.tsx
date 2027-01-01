import { memo, type MouseEvent, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import rehypeHighlight from "rehype-highlight";
import rehypeKatex from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import "highlight.js/styles/github-dark.css";
import "katex/dist/katex.min.css";
import { api } from "../api";
import { t } from "../i18n";
import { confirmAction, showAlert } from "../dialogs";

/**
 * Testo del modello: Markdown con tabelle, codice evidenziato e formule.
 * È la parte più pesante dell'interfaccia: si carica alla prima risposta da
 * mostrare (vedi `Markdown.tsx`).
 */
const MarkdownRenderer = memo(function MarkdownRenderer({ text }: { text: string }) {
  return (
    <div className="markdown">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath, remarkLineBreaks]}
        rehypePlugins={[rehypeKatex, rehypeHighlight]}
        components={{
          a: ({ href, children }) => <ExternalLink href={href}>{children}</ExternalLink>,
          img: ({ src, alt }) => <SafeImage src={src} alt={alt} />,
        }}
      >
        {normalizeMath(text)}
      </ReactMarkdown>
    </div>
  );
});

export default MarkdownRenderer;

type MdNode = { type: string; value?: string; children?: MdNode[] };

/**
 * Gli a capo singoli diventano a capo veri, come nelle altre app di chat:
 * in Markdown puro una poesia o un elenco scritto riga per riga finirebbe su
 * un'unica riga. Tocca solo il testo normale, non il codice né le formule.
 */
function remarkLineBreaks() {
  const visit = (node: MdNode) => {
    if (!node.children) return;
    node.children = node.children.flatMap((child) => {
      if (child.type !== "text" || !child.value?.includes("\n")) {
        visit(child);
        return [child];
      }
      return child.value.split(/\r?\n/).flatMap((part, index): MdNode[] => {
        const text: MdNode[] = part ? [{ type: "text", value: part }] : [];
        return index === 0 ? text : [{ type: "break" }, ...text];
      });
    });
  };
  return (tree: MdNode) => visit(tree);
}

/**
 * Un collegamento scritto dal modello. Non si apre nella finestra dell'app
 * (il guscio lo bloccherebbe comunque) ma nel browser di sistema, e prima si
 * mostra l'indirizzo vero: il testo del collegamento può dire tutt'altro.
 */
function ExternalLink({ href, children }: { href?: string; children: ReactNode }) {
  const web = href && /^(https?:|mailto:)/i.test(href);
  if (!web) return <span className="link-disabled">{children}</span>;

  const openIt = async (event: MouseEvent) => {
    event.preventDefault();
    const settings = await api.securitySettings().catch(() => null);
    const ask = settings?.confirmLinks ?? true;
    if (ask && !(await confirmAction(t("Aprire nel browser questo indirizzo?\n\n{url}", { url: href }), false))) return;
    api.openExternal(href).catch((e) => showAlert(String(e)));
  };

  const onAuxClick = (event: MouseEvent) => {
    event.preventDefault();
    if (event.button === 1) void openIt(event);
  };

  return (
    <a href={href} title={href} rel="noopener noreferrer" onClick={openIt} onAuxClick={onAuxClick}>
      {children}
    </a>
  );
}

/**
 * Blocca immagini remote `http(s):` nei messaggi Markdown per evitare tracking
 * pixel o esfiltrazione automatica di dati dal contesto.
 */
function SafeImage({ src, alt }: { src?: string; alt?: string }) {
  if (!src) return null;
  const local = /^(data:image\/|blob:|asset:|https?:\/\/asset\.localhost\/)/i.test(src);
  if (!local) {
    return <span className="link-disabled">{alt ? `[${alt}]` : "[img]"}</span>;
  }
  return <img src={src} alt={alt ?? ""} loading="lazy" />;
}

/**
 * Molti modelli scrivono le formule come `\( ... \)` e `\[ ... \]`; il
 * componente Markdown capisce solo `$ ... $` e `$$ ... $$`. Qui si converte la
 * prima forma nella seconda, lasciando intatto il codice.
 */
export function normalizeMath(text: string): string {
  // Salta blocchi recintati (3+ backtick o tilde) e codice in linea, convertendo
  // solo le formule nel testo normale.
  return text.replace(
    /(`{3,})[\s\S]*?(?:\1|$)|(~{3,})[\s\S]*?(?:\2|$)|(`+)[^`\n]*?\3|\\\[([\s\S]+?)\\\]|\\\(([\s\S]+?)\\\)/g,
    (match, _bt, _tl, _inl, displayFormula: string | undefined, inlineFormula: string | undefined) => {
      if (displayFormula !== undefined) return `\n$$\n${displayFormula.trim()}\n$$\n`;
      if (inlineFormula !== undefined) return `$${inlineFormula.trim()}$`;
      return match;
    },
  );
}
