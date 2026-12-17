// Generated NSH module (nshm) entry for `si-glyph`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-si-glyph";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "si-glyph" as const;

export const meta = {
  prefix: "si-glyph",
  name: "SmartIcons Glyph",
  author: "Huy Nguyen (chutichhuy) / SmartIcons",
  license: "CC-BY-SA-4.0",
  count: 799,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
