import { useState } from "react";

export interface AgentIconProps {
  id?: string;
  name: string;
  exePath?: string;
  isUwp?: boolean;
  iconDataUrl?: string;
  size?: "sm" | "md";
}

type BrandKind =
  | "antigravity"
  | "claude"
  | "codex"
  | "chatgpt"
  | "gemini"
  | "cursor"
  | "windsurf"
  | "trae"
  | "kiro"
  | "chrome"
  | "edge"
  | "brave"
  | "powershell"
  | "cli"
  | "generic";

export function iconCacheKey(agent: {
  id?: string;
  exePath?: string;
  isUwp?: boolean;
  uwpPackageName?: string;
  uwpAumid?: string;
}): string {
  return [
    agent.id ?? "",
    agent.isUwp ? "1" : "0",
    (agent.exePath ?? "").trim().toLowerCase(),
    (agent.uwpPackageName ?? "").trim().toLowerCase(),
    (agent.uwpAumid ?? "").trim().toLowerCase(),
  ].join("|");
}

function detectBrand(id: string, name: string, exePath: string): BrandKind {
  const hay = `${id} ${name} ${exePath}`.toLowerCase();
  if (hay.includes("antigravity")) return "antigravity";
  if (hay.includes("claude")) return "claude";
  if (hay.includes("codex")) return "codex";
  if (hay.includes("chatgpt") || hay.includes("openai")) return "chatgpt";
  if (hay.includes("gemini")) return "gemini";
  if (hay.includes("cursor")) return "cursor";
  if (hay.includes("windsurf")) return "windsurf";
  if (hay.includes("trae")) return "trae";
  if (hay.includes("kiro")) return "kiro";
  if (hay.includes("chrome")) return "chrome";
  if (hay.includes("msedge") || hay.includes("edge.exe")) return "edge";
  if (hay.includes("brave")) return "brave";
  if (hay.includes("powershell") || hay.includes("pwsh")) return "powershell";
  if (
    hay.includes("cmd.exe") ||
    hay.includes("windows terminal") ||
    hay.includes("wt.exe") ||
    hay.includes("cli") ||
    hay.includes("terminal")
  ) {
    return "cli";
  }
  return "generic";
}

function BrandGlyph({ brand, name }: { brand: BrandKind; name: string }) {
  switch (brand) {
    case "antigravity":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <path
            d="M12 3.2L19.2 19.6L15.4 17.8L12 10L8.6 17.8L4.8 19.6L12 3.2Z"
            fill="currentColor"
          />
          <circle cx="12" cy="14.6" r="1.9" fill="currentColor" opacity="0.82" />
        </svg>
      );
    case "claude":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <path
            d="M12 2.8v18.4M2.8 12h18.4M5.5 5.5l13 13M18.5 5.5l-13 13M8.3 3.4l7.4 17.2M20.6 8.3L3.4 15.7M15.7 3.4L8.3 20.6M3.4 8.3l17.2 7.4"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
          />
        </svg>
      );
    case "codex":
    case "chatgpt":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="none" aria-hidden="true">
          <path
            d="M12 4.2a4.3 4.3 0 0 1 3.9 2.5 4.3 4.3 0 0 1 3.9 4.3 4.3 4.3 0 0 1-1.9 3.6 4.3 4.3 0 0 1-3.1 5.1 4.3 4.3 0 0 1-4.8-.9 4.3 4.3 0 0 1-5-2.1 4.3 4.3 0 0 1-.8-4.7 4.3 4.3 0 0 1 2.4-5.2A4.3 4.3 0 0 1 12 4.2Z"
            stroke="currentColor"
            strokeWidth="1.8"
          />
          <polygon
            points="12,8.4 15.1,10.2 15.1,13.8 12,15.6 8.9,13.8 8.9,10.2"
            stroke="currentColor"
            strokeWidth="1.6"
          />
        </svg>
      );
    case "gemini":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="currentColor" aria-hidden="true">
          <path d="M12 2.5C12.9 7.8 16.2 11.1 21.5 12C16.2 12.9 12.9 16.2 12 21.5C11.1 16.2 7.8 12.9 2.5 12C7.8 11.1 11.1 7.8 12 2.5Z" />
        </svg>
      );
    case "cursor":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <polygon points="12,3 20,7.5 20,16.5 12,21 4,16.5 4,7.5" stroke="currentColor" strokeWidth="1.8" />
          <path d="M12 3v9l8 4.5M12 12L4 16.5" stroke="currentColor" strokeWidth="1.6" />
          <polygon points="12,12 18,8.6 12,5.3 6,8.6" fill="currentColor" opacity="0.28" />
        </svg>
      );
    case "windsurf":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="none" aria-hidden="true">
          <path
            d="M4.2 16.5C7 16.5 7.4 7.5 10.6 7.5C13.6 7.5 13.4 16.5 16.8 16.5C18.4 16.5 19.2 14.8 19.8 12.2"
            stroke="currentColor"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
          <path
            d="M6 19.2C9 19.2 10.2 14.5 12.8 14.5C15.4 14.5 16.5 19.2 19.2 19.2"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
            opacity="0.6"
          />
        </svg>
      );
    case "trae":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <path
            d="M5 6.5h14M12 6.5V18"
            stroke="currentColor"
            strokeWidth="2.6"
            strokeLinecap="round"
          />
          <circle cx="17.5" cy="16.5" r="2" fill="currentColor" />
        </svg>
      );
    case "kiro":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <path
            d="M6.5 18.5V11a5.5 5.5 0 0 1 11 0v7.5l-2.4-1.8-2.1 1.8-2-1.8-2.1 1.8-2.4-1.8Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <circle cx="10" cy="11.2" r="1.2" fill="currentColor" />
          <circle cx="14" cy="11.2" r="1.2" fill="currentColor" />
        </svg>
      );
    case "chrome":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="none" aria-hidden="true">
          <circle cx="12" cy="12" r="8.5" stroke="currentColor" strokeWidth="1.9" />
          <circle cx="12" cy="12" r="3.4" stroke="currentColor" strokeWidth="1.9" />
          <path d="M12 8.6h7.8M9 13.7L5.1 7M14.9 13.7L11 20.5" stroke="currentColor" strokeWidth="1.8" />
        </svg>
      );
    case "edge":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="none" aria-hidden="true">
          <path
            d="M19.8 11.8c0-4.4-3.5-8-7.9-8-4.2 0-7.7 3.3-7.9 7.5 1.3-1.4 3.4-2 5.4-1.5 2.4.6 3.5 2.7 3 4.8-.6 2.1-2.8 3.2-5 2.8a8 8 0 0 0 11.7-2.6"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
          />
        </svg>
      );
    case "brave":
      return (
        <svg viewBox="0 0 24 24" className="size-[62%]" fill="none" aria-hidden="true">
          <path
            d="M12 3.2l6.8 2.7-.9 8.2L12 20.8l-5.9-6.7-.9-8.2L12 3.2Z"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <path d="M9 10.5l3 1.5 3-1.5M10 15l2 1.2 2-1.2" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
        </svg>
      );
    case "powershell":
      return (
        <svg viewBox="0 0 24 24" className="size-[64%]" fill="none" aria-hidden="true">
          <path
            d="M6.5 7.5l5.2 4.5-5.2 4.5M12.5 16.5h5"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "cli":
      return (
        <svg viewBox="0 0 24 24" className="size-[60%]" fill="none" aria-hidden="true">
          <path
            d="M6 8l4.5 4L6 16M12.5 16H18"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "generic": {
      const letter = name.trim().slice(0, 1).toUpperCase() || "A";
      return <span className="text-sm font-bold leading-none select-none">{letter}</span>;
    }
  }
}

export default function AgentIcon({
  id = "",
  name,
  exePath = "",
  iconDataUrl,
  size = "md",
}: AgentIconProps) {
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const brand = detectBrand(id, name, exePath);
  const showNativeImage = Boolean(iconDataUrl && failedUrl !== iconDataUrl);
  const sizeClass =
    size === "sm"
      ? "size-8 rounded-[var(--radius-md)]"
      : "size-9 rounded-[var(--radius-lg)]";

  if (showNativeImage) {
    return (
      <span className={`aph-agent-icon-tile aph-agent-icon-native ${sizeClass}`}>
        <img
          src={iconDataUrl}
          alt=""
          aria-hidden="true"
          className="size-[72%] object-contain select-none"
          draggable={false}
          onError={() => setFailedUrl(iconDataUrl ?? null)}
        />
      </span>
    );
  }

  return (
    <span className={`aph-agent-icon-tile aph-agent-brand-${brand} ${sizeClass}`}>
      <BrandGlyph brand={brand} name={name} />
    </span>
  );
}
