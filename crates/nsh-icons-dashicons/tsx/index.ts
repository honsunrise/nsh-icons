// Generated NSH module (nshm) entry for `dashicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-dashicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "dashicons" as const;

export const meta = {
  prefix: "dashicons",
  name: "Dashicons",
  author: "WordPress",
  license: "GPL-2.0-or-later",
  count: 342,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
