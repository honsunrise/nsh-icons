// Generated NSH module (nshm) entry for `streamline-ultimate`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-ultimate";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-ultimate" as const;

export const meta = {
  prefix: "streamline-ultimate",
  name: "Streamline Ultimate",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 2000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
