// Generated NSH module (nshm) entry for `wordpress`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-wordpress";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "wordpress" as const;

export const meta = {
  prefix: "wordpress",
  name: "WordPress Icons",
  author: "WordPress contributors",
  license: "GPL-2.0-or-later",
  count: 348,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
