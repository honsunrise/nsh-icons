// Generated NSH module (nshm) entry for `prime`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-prime";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "prime" as const;

export const meta = {
  prefix: "prime",
  name: "PrimeIcons",
  author: "PrimeTek",
  license: "MIT",
  count: 313,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
