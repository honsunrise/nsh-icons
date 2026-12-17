// Generated NSH module (nshm) entry for `cif`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-cif";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "cif" as const;

export const meta = {
  prefix: "cif",
  name: "CoreUI Flags",
  author: "creativeLabs Łukasz Holeczek",
  license: "CC0-1.0",
  count: 198,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
