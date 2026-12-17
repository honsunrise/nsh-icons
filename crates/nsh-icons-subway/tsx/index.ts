// Generated NSH module (nshm) entry for `subway`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-subway";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "subway" as const;

export const meta = {
  prefix: "subway",
  name: "Subway Icon Set",
  author: "Mariusz Ostrowski",
  license: "CC-BY-4.0",
  count: 306,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
