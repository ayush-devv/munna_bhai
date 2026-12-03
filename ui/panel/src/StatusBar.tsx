type Status = "Idle" | "Capturing" | "Thinking" | "CacheHit";

export function StatusBar({ status, model }: { status: Status; model: string }) {
  return (
    <header className="status">
      {status}
      {model ? ` · ${model}` : ""}
    </header>
  );
}