// Generated NSH module (nshm) entry for `mage`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mage";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mage" as const;

export const meta = {
  prefix: "mage",
  name: "Mage Icons",
  author: "Mage Icons",
  license: "Apache-2.0",
  count: 1093,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
