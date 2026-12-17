// Generated NSH module (nshm) entry for `maki`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-maki";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "maki" as const;

export const meta = {
  prefix: "maki",
  name: "Maki",
  author: "Mapbox",
  license: "CC0-1.0",
  count: 215,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
