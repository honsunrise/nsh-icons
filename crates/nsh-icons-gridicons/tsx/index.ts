// Generated NSH module (nshm) entry for `gridicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-gridicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "gridicons" as const;

export const meta = {
  prefix: "gridicons",
  name: "Gridicons",
  author: "Automattic, Inc.",
  license: "GPL-2.0-or-later",
  count: 207,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
