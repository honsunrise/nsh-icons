// Generated NSH module (nshm) entry for `streamline-freehand`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-freehand";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-freehand" as const;

export const meta = {
  prefix: "streamline-freehand",
  name: "Streamline Freehand",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
