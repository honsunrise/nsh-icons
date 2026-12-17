// Generated NSH module (nshm) entry for `osmic`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-osmic";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "osmic" as const;

export const meta = {
  prefix: "osmic",
  name: "Osmic",
  author: "GMGeo",
  license: "CC0-1.0",
  count: 169,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
