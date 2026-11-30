import { useId } from "react";

// Stackyard mark: a terminal prompt followed by three lines stepping down to the
// right, read as "> stack". Colors come from the theme's logo tokens.
export function Logo({ size = 28 }: { size?: number }) {
  const id = `sy-logo-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const fill = `url(#${id})`;
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <defs>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="28" y1="0" x2="58" y2="0">
          <stop offset="0" style={{ stopColor: "var(--logo-2)" }} />
          <stop offset="1" style={{ stopColor: "var(--logo-1)" }} />
        </linearGradient>
      </defs>
      <path d="M9 19l12 13-12 13" fill="none" stroke="var(--logo-2)" strokeWidth="7" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="28" y="15" width="20" height="8" rx="4" fill={fill} stroke="none" />
      <rect x="33" y="28" width="20" height="8" rx="4" fill={fill} stroke="none" />
      <rect x="38" y="41" width="20" height="8" rx="4" fill={fill} stroke="none" />
    </svg>
  );
}
