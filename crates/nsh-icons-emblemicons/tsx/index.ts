// Generated NSH module (nshm) entry for `emblemicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-emblemicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "emblemicons" as const;

export const meta = {
  prefix: "emblemicons",
  name: "Emblemicons",
  author: "Manish Bharvey",
  license: "MIT",
  count: 1064,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
