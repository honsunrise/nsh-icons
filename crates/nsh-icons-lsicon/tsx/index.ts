// Generated NSH module (nshm) entry for `lsicon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-lsicon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "lsicon" as const;

export const meta = {
  prefix: "lsicon",
  name: "Lsicon",
  author: "Wis Design (seergb)",
  license: "MIT",
  count: 1006,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
