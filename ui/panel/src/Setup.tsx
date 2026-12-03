import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";

export function Setup({ onDismiss }: { onDismiss: () => void }) {
  return (
    <div className="setup">
      <p>Screen recording permission is required.</p>
      <button type="button" onClick={() => invoke("open_permission_settings")}>
        Open Settings
      </button>{" "}
      <button type="button" onClick={onDismiss}>
        Dismiss
      </button>
    </div>
  );
}