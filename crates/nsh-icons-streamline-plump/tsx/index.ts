// Generated NSH module (nshm) entry for `streamline-plump`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-plump";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-plump" as const;

export const meta = {
  prefix: "streamline-plump",
  name: "Streamline Plump",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 1505,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
