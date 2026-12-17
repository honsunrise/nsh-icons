// Generated NSH module (nshm) entry for `oi`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-oi";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "oi" as const;

export const meta = {
  prefix: "oi",
  name: "Open Iconic",
  author: "Waybury",
  license: "MIT",
  count: 223,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
