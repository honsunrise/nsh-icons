// Generated NSH module (nshm) entry for `iconito`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-iconito";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "iconito" as const;

export const meta = {
  prefix: "iconito",
  name: "Free Food Icons",
  author: "Iconito",
  license: "MIT",
  count: 240,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
