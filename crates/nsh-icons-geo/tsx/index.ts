// Generated NSH module (nshm) entry for `geo`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-geo";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "geo" as const;

export const meta = {
  prefix: "geo",
  name: "Geoglyphs",
  author: "CUGOS",
  license: "MIT",
  count: 30,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
