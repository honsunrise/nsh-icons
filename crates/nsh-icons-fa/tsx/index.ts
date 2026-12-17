// Generated NSH module (nshm) entry for `fa`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fa";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fa" as const;

export const meta = {
  prefix: "fa",
  name: "Font Awesome 4",
  author: "Dave Gandy",
  license: "OFL-1.1",
  count: 786,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
