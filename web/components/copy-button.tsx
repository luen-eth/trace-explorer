"use client";

import { useEffect, useRef, useState } from "react";

import { Icon } from "./icon";

type CopyState = "idle" | "copied" | "failed";

/**
 * Copy a full value (address, hash, bytecode) to the clipboard. The parent link
 * or cell shows the truncated value; this button always copies the full one.
 */
export function CopyButton({
  value,
  label = "Copy value",
  compact = false,
}: {
  value: string;
  label?: string;
  compact?: boolean;
}) {
  const [state, setState] = useState<CopyState>("idle");
  const timer = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, []);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(value);
      setState("copied");
    } catch {
      setState("failed");
    }
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("idle"), 1600);
  }

  return (
    <button
      type="button"
      className={compact ? "copy-button copy-button-compact" : "copy-button"}
      onClick={handleCopy}
      aria-label={`${label}: copy ${value}`}
      title={label}
      data-state={state}
    >
      <span aria-hidden="true" className="copy-glyph">
        {state === "failed" ? "!" : <Icon name={state === "copied" ? "check" : "copy"} size={15} />}
      </span>
      <span className="visually-hidden" role="status" aria-live="polite">
        {state === "copied" ? "Copied" : state === "failed" ? "Copy failed" : ""}
      </span>
    </button>
  );
}
