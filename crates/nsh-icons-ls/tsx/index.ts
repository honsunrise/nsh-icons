// Generated NSH module (nshm) entry for `ls`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ls";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ls" as const;

export const meta = {
  prefix: "ls",
  name: "Ligature Symbols",
  author: "Kazuyuki Motoyama",
  license: "OFL-1.1",
  count: 313,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
