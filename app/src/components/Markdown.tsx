import { createContext, useContext, useEffect, useState, useSyncExternalStore, type MouseEvent, type ReactNode } from "react";
import ReactMarkdown, { defaultUrlTransform, type Components } from "react-markdown";
import remarkGfm from "remark-gfm";

import { useT } from "../i18n";
import { api } from "../lib/api";
import { documentPath, requestDocument } from "../lib/documentLinks";
import { onAppearanceChange, shownTheme } from "../lib/theme";

// Local targets only reach our custom components, never a WebView href or image request.
function transform(url: string, key: string) {
  if (key === "href" || key === "src") return documentPath(url) ? url : defaultUrlTransform(url);
  return defaultUrlTransform(url);
}

const MarkdownSource = createContext("");

/** Render a complete or streaming Markdown message, keeping its original fence boundaries available. */
export function Markdown({ text }: { text: string }) {
  return (
    <div className="md">
      <MarkdownSource.Provider value={text}>
        <ReactMarkdown remarkPlugins={[remarkGfm]} components={COMPONENTS} urlTransform={transform}>
          {text}
        </ReactMarkdown>
      </MarkdownSource.Provider>
    </div>
  );
}

const InsideLink = createContext(false);

/** CommonMark also emits a code node at EOF. Wait for the matching fence before rendering a draft. */
const CodeBlock: Components["pre"] = ({ node, children }) => {
  const markdown = useContext(MarkdownSource);
  const code = node?.children[0];
  const fallback = <pre>{children}</pre>;
  if (code?.type !== "element" || !node?.position) return fallback;
  if (!/^language-mermaid$/i.test(String(code.properties.className))) return fallback;
  const content = code.children[0];
  if (content?.type !== "text") return fallback;
  const block = markdown.slice(node.position.start.offset, node.position.end.offset);
  const opening = /^(`{3,}|~{3,})/.exec(block)?.[1];
  const closing = /[\r\n][ \t>]*(`{3,}|~{3,})[ \t]*$/.exec(block)?.[1];
  if (!opening || !closing?.startsWith(opening)) return fallback;

  // Only accept sequence diagrams. Front matter and init directives can override renderer settings.
  const source = content.value.trim();
  if (!/^(?:%%[^\n]*\n\s*)*sequenceDiagram\b/i.test(source) || /%%\s*\{/.test(source)) return fallback;
  return <SequenceDiagram key={source} source={source}>{fallback}</SequenceDiagram>;
};

/** Keep each diagram's view local. Reuse the original code block for source, loading and errors. */
function SequenceDiagram({ source, children }: { source: string; children: ReactNode }) {
  const t = useT();
  const [showCode, setShowCode] = useState(false);
  const dark = useSyncExternalStore(onAppearanceChange, () => shownTheme()?.base !== "light");
  const [src, setSrc] = useState<string>();
  useEffect(() => {
    let current = true;
    void import("../lib/sequenceDiagram")
      .then(({ renderSequence }) => current ? renderSequence(source, dark) : undefined)
      .catch(() => undefined)
      .then((image) => { if (current) setSrc(image); });
    return () => { current = false; };
  }, [source, dark]);

  if (!src) return children;
  return (
    <div className="md-sequence">
      <div className="settings-segmented">
        <button type="button" className={showCode ? "is-on" : ""} aria-pressed={showCode} onClick={() => setShowCode(true)}>
          {t("chat.diagramCode")}
        </button>
        <button type="button" className={showCode ? "" : "is-on"} aria-pressed={!showCode} onClick={() => setShowCode(false)}>
          {t("chat.diagramPreview")}
        </button>
      </div>
      <pre hidden={showCode}>
        <img src={src} alt={source} onError={() => setSrc(undefined)} />
      </pre>
      {showCode && children}
    </div>
  );
}

function Image({ src, alt, title }: { src?: string; alt?: string; title?: string }) {
  const linked = useContext(InsideLink);
  if (src && /^https?:\/\//i.test(src)) return <img src={src} alt={alt} title={title} />;
  if (linked) return <span>{alt || src}</span>;
  return <Link href={src ?? ""}>{alt || src}</Link>;
}

const COMPONENTS: Components = {
  pre: CodeBlock,
  a: ({ href, children }) => (
    <InsideLink.Provider value={true}><Link href={href ?? ""}>{children}</Link></InsideLink.Provider>
  ),
  img: Image,
  // 表格放进能横向滚动的框里，太宽时不撑开整个对话。
  table: ({ children }) => (
    <div className="md-table">
      <table>{children}</table>
    </div>
  ),
};

/** 网址后面紧跟的中文、全角标点（"https://a.com/x，看到"）不算网址：自动识别的链接在这里截断。 */
const NOT_URL = /[\u0080-\uffff]/;

function Link({ href, children }: { href: string; children: ReactNode }) {
  if (!/^https?:\/\//i.test(href)) {
    const path = documentPath(href);
    if (!path) return <span className="md-link-text">{children}</span>;
    return (
      <button type="button" className="md-document" title={path} onClick={(event) => {
        event.stopPropagation();
        requestDocument(event.currentTarget, path);
      }}>
        {children}
      </button>
    );
  }
  let url = href;
  let rest = "";
  // 只截断自动识别的（显示的文字就是网址本身）；[文字](网址) 写法的照原样。
  if (typeof children === "string" && /^https?:\/\//i.test(children)) {
    const cut = children.search(NOT_URL);
    if (cut > 0) {
      url = children.slice(0, cut);
      rest = children.slice(cut);
    }
  }
  const open = (e: MouseEvent) => {
    e.preventDefault();
    void api.openUrl(url).catch(() => {});
  };
  return (
    <>
      <a href={url} title={url} onClick={open}>
        {rest ? url : children}
      </a>
      {rest}
    </>
  );
}
