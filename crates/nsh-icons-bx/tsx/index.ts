// Generated NSH module (nshm) entry for `bx`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bx";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bx" as const;

export const meta = {
  prefix: "bx",
  name: "Boxicons Basic",
  author: "Boxicons",
  license: "MIT",
  count: 1884,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
