// Generated NSH module (nshm) entry for `cib`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-cib";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "cib" as const;

export const meta = {
  prefix: "cib",
  name: "CoreUI Brands",
  author: "creativeLabs Łukasz Holeczek",
  license: "CC0-1.0",
  count: 828,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
