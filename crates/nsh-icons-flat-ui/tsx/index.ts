// Generated NSH module (nshm) entry for `flat-ui`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-flat-ui";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "flat-ui" as const;

export const meta = {
  prefix: "flat-ui",
  name: "Flat UI Icons",
  author: "Designmodo, Inc.",
  license: "MIT",
  count: 101,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
