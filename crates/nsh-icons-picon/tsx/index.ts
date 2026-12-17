// Generated NSH module (nshm) entry for `picon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-picon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "picon" as const;

export const meta = {
  prefix: "picon",
  name: "Picon",
  author: "Picon Contributors",
  license: "OFL-1.1",
  count: 1007,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
