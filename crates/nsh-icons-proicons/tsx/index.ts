// Generated NSH module (nshm) entry for `proicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-proicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "proicons" as const;

export const meta = {
  prefix: "proicons",
  name: "ProIcons",
  author: "ProCode",
  license: "MIT",
  count: 544,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
