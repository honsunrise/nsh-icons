// Generated NSH module (nshm) entry for `ion`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ion";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ion" as const;

export const meta = {
  prefix: "ion",
  name: "Ionicons",
  author: "Ionic",
  license: "MIT",
  count: 1357,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
