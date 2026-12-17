// Generated NSH module (nshm) entry for `hugeicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-hugeicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "hugeicons" as const;

export const meta = {
  prefix: "hugeicons",
  name: "Huge Icons",
  author: "Hugeicons",
  license: "MIT",
  count: 6138,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
