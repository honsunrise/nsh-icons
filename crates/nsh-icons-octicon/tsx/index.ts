// Generated NSH module (nshm) entry for `octicon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-octicon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "octicon" as const;

export const meta = {
  prefix: "octicon",
  name: "Octicons",
  author: "GitHub Inc.",
  license: "MIT",
  count: 784,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
