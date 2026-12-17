// Generated NSH module (nshm) entry for `pepicons-print`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pepicons-print";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pepicons-print" as const;

export const meta = {
  prefix: "pepicons-print",
  name: "Pepicons Print",
  author: "CyCraft",
  license: "CC-BY-4.0",
  count: 1275,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
