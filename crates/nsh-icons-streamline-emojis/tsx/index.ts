// Generated NSH module (nshm) entry for `streamline-emojis`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-emojis";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-emojis" as const;

export const meta = {
  prefix: "streamline-emojis",
  name: "Streamline Emojis",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 787,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
