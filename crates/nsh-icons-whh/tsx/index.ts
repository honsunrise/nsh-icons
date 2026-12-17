// Generated NSH module (nshm) entry for `whh`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-whh";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "whh" as const;

export const meta = {
  prefix: "whh",
  name: "WebHostingHub Glyphs",
  author: "WebHostingHub (WebHostingHub Glyphs)",
  license: "OFL-1.1 AND CC-BY-3.0",
  count: 2129,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
