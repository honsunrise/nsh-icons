// Generated NSH module (nshm) entry for `humbleicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-humbleicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "humbleicons" as const;

export const meta = {
  prefix: "humbleicons",
  name: "Humbleicons",
  author: "Jiří Zralý",
  license: "MIT",
  count: 286,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
