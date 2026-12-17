// Generated NSH module (nshm) entry for `gis`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-gis";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "gis" as const;

export const meta = {
  prefix: "gis",
  name: "Font-GIS",
  author: "Jean-Marc Viglino",
  license: "CC-BY-4.0",
  count: 367,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
