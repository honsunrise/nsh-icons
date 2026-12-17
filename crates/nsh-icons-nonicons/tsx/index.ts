// Generated NSH module (nshm) entry for `nonicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-nonicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "nonicons" as const;

export const meta = {
  prefix: "nonicons",
  name: "Nonicons",
  author: "yamatsum",
  license: "MIT",
  count: 69,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
