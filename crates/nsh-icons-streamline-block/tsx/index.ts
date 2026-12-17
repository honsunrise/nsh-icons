// Generated NSH module (nshm) entry for `streamline-block`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-block";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-block" as const;

export const meta = {
  prefix: "streamline-block",
  name: "Streamline Block",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 300,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
