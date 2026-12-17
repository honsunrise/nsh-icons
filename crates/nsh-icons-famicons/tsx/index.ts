// Generated NSH module (nshm) entry for `famicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-famicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "famicons" as const;

export const meta = {
  prefix: "famicons",
  name: "Famicons",
  author: "Family",
  license: "MIT",
  count: 1342,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
