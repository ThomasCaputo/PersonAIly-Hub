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
        components={{ a: ({ href, children }) => <ExternalLink href={href}>{children}</ExternalLink> }}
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

  return (
    <a href={href} title={href} onClick={openIt}>
      {children}
    </a>
  );
}

/**
 * Molti modelli scrivono le formule come `\( ... \)` e `\[ ... \]`; il
 * componente Markdown capisce solo `$ ... $` e `$$ ... $$`. Qui si converte la
 * prima forma nella seconda, lasciando intatto il codice.
 */
export function normalizeMath(text: string): string {
  // Le parti di indice dispari sono codice (blocchi ``` o `in linea`).
  return text
    .split(/(```[\s\S]*?(?:```|$)|`[^`\n]*`)/g)
    .map((part, index) =>
      index % 2 === 1
        ? part
        : part
            .replace(/\\\[([\s\S]+?)\\\]/g, (_, formula) => `\n$$\n${formula.trim()}\n$$\n`)
            .replace(/\\\(([\s\S]+?)\\\)/g, (_, formula) => `$${formula.trim()}$`),
    )
    .join("");
}
