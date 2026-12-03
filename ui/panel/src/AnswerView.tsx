export function AnswerView({ text }: { text: string }) {
  return <section className="answer">{text || "Waiting for capture…"}</section>;
}