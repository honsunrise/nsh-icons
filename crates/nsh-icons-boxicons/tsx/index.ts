// Generated NSH module (nshm) entry for `boxicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-boxicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "boxicons" as const;

export const meta = {
  prefix: "boxicons",
  name: "Boxicons",
  author: "Boxicons",
  license: "MIT",
  count: 4063,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
