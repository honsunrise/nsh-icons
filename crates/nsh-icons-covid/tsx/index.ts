// Generated NSH module (nshm) entry for `covid`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-covid";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "covid" as const;

export const meta = {
  prefix: "covid",
  name: "Streamline Covid",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 142,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
