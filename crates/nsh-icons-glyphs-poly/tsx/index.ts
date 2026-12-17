// Generated NSH module (nshm) entry for `glyphs-poly`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-glyphs-poly";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "glyphs-poly" as const;

export const meta = {
  prefix: "glyphs-poly",
  name: "Glyphs Poly",
  author: "Goran Spasojevic",
  license: "MIT",
  count: 860,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
