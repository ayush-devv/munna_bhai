import { useState } from "react";

type Segment =
  | { kind: "text"; text: string }
  | { kind: "code"; lang: string; text: string };

/** Split text on fenced ``` blocks. An unclosed fence (mid-stream) is still treated as code. */
export function parseSegments(src: string): Segment[] {
  const out: Segment[] = [];
  const lines = src.split("\n");
  let buf: string[] = [];
  let inCode = false;
  let lang = "";

  const flush = () => {
    if (inCode) {
      out.push({ kind: "code", lang, text: buf.join("\n") });
    } else {
      const text = buf.join("\n");
      if (text.length > 0) out.push({ kind: "text", text });
    }
    buf = [];
  };

  for (const line of lines) {
    const fence = /^\s*```(.*)$/.exec(line);
    if (fence) {
      flush();
      if (inCode) {
        inCode = false;
        lang = "";
      } else {
        inCode = true;
        lang = fence[1].trim();
      }
      continue;
    }
    buf.push(line);
  }
  flush();
  return out;
}

function CodeBlock({ lang, text }: { lang: string; text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch (e) {
      console.error("clipboard write failed", e);
    }
  };
  return (
    <div className="code-block">
      <div className="code-head">
        <span className="code-lang">{lang || "code"}</span>
        <button type="button" className="btn-small" onClick={() => void copy()}>
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre>
        <code>{text}</code>
      </pre>
    </div>
  );
}

export function AnswerView({ text, placeholder }: { text: string; placeholder?: string }) {
  if (!text) {
    return placeholder ? <div className="answer muted">{placeholder}</div> : null;
  }
  return (
    <div className="answer">
      {parseSegments(text).map((seg, i) =>
        seg.kind === "code" ? (
          <CodeBlock key={i} lang={seg.lang} text={seg.text} />
        ) : (
          <div key={i} className="answer-text">
            {seg.text}
          </div>
        ),
      )}
    </div>
  );
}
