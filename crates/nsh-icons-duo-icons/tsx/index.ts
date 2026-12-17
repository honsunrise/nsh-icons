// Generated NSH module (nshm) entry for `duo-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-duo-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "duo-icons" as const;

export const meta = {
  prefix: "duo-icons",
  name: "Duoicons",
  author: "fernandcf",
  license: "MIT",
  count: 91,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
