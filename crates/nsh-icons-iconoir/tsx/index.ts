// Generated NSH module (nshm) entry for `iconoir`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-iconoir";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "iconoir" as const;

export const meta = {
  prefix: "iconoir",
  name: "Iconoir",
  author: "Luca Burgio and Iconoir contributors",
  license: "MIT",
  count: 1671,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
