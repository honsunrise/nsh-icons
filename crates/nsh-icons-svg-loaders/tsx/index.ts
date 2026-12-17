// Generated NSH module (nshm) entry for `svg-loaders`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-svg-loaders";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "svg-loaders" as const;

export const meta = {
  prefix: "svg-loaders",
  name: "SVG Loaders",
  author: "Sam Herbert",
  license: "MIT",
  count: 12,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
