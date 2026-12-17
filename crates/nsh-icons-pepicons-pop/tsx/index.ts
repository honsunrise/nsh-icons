// Generated NSH module (nshm) entry for `pepicons-pop`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pepicons-pop";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pepicons-pop" as const;

export const meta = {
  prefix: "pepicons-pop",
  name: "Pepicons Pop",
  author: "CyCraft",
  license: "CC-BY-4.0",
  count: 1275,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
