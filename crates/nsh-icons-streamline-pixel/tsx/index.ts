// Generated NSH module (nshm) entry for `streamline-pixel`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-pixel";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-pixel" as const;

export const meta = {
  prefix: "streamline-pixel",
  name: "Streamline Pixel",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 662,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
