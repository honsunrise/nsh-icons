// Generated NSH module (nshm) entry for `energy-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-energy-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "energy-icons" as const;

export const meta = {
  prefix: "energy-icons",
  name: "Energy Icons",
  author: "Sam Passmore",
  license: "MIT",
  count: 8252,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
