// Generated NSH module (nshm) entry for `griddy-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-griddy-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "griddy-icons" as const;

export const meta = {
  prefix: "griddy-icons",
  name: "Griddy Icons",
  author: "Griddy Icons",
  license: "MIT",
  count: 2318,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
