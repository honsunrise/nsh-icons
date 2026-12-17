// Generated NSH module (nshm) entry for `circum`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-circum";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "circum" as const;

export const meta = {
  prefix: "circum",
  name: "Circum Icons",
  author: "Klarr Agency",
  license: "MPL-2.0",
  count: 288,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
