// Generated NSH module (nshm) entry for `streamline-cyber-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-cyber-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-cyber-color" as const;

export const meta = {
  prefix: "streamline-cyber-color",
  name: "Streamline Cyber Color",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 500,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
