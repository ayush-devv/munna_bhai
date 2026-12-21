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
  return expandBareCodeSegments(out);
}

const BARE_CODE_START =
  /^(import\s|export\s|const\s|let\s|var\s|function\s|class\s|interface\s|type\s|async\s|public\s|private\s|#include|def\s|package\s)/m;

/** Model sometimes omits ``` fences — still render as a normal (full-height) code block. */
function expandBareCodeSegments(segments: Segment[]): Segment[] {
  const expanded: Segment[] = [];
  for (const seg of segments) {
    if (seg.kind !== "text") {
      expanded.push(seg);
      continue;
    }
    expanded.push(...splitBareCode(seg.text));
  }
  return expanded;
}

function splitBareCode(text: string): Segment[] {
  const idx = text.search(BARE_CODE_START);
  if (idx < 0) return [{ kind: "text", text }];
  const before = text.slice(0, idx).replace(/\s+$/, "");
  const code = text.slice(idx).replace(/\s+$/, "");
  const lineCount = code.split("\n").length;
  if (lineCount < 2 && !code.includes("{")) {
    return [{ kind: "text", text }];
  }
  const out: Segment[] = [];
  if (before.length > 0) out.push({ kind: "text", text: before });
  out.push({ kind: "code", lang: "", text: code });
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

function AnswerText({ text }: { text: string }) {
  const parts = text.split(/(`[^`\n]+`)/g);
  return (
    <div className="answer-text">
      {parts.map((part, i) =>
        part.length >= 2 && part.startsWith("`") && part.endsWith("`") ? (
          <code key={i} className="inline-code">
            {part.slice(1, -1)}
          </code>
        ) : (
          <span key={i}>{part}</span>
        ),
      )}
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
          <AnswerText key={i} text={seg.text} />
        ),
      )}
    </div>
  );
}
