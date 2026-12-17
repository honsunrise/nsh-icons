// Generated NSH module (nshm) entry for `glyphs`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-glyphs";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "glyphs" as const;

export const meta = {
  prefix: "glyphs",
  name: "Glyphs",
  author: "Goran Spasojevic",
  license: "MIT",
  count: 3440,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
