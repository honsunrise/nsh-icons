// Generated NSH module (nshm) entry for `charm`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-charm";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "charm" as const;

export const meta = {
  prefix: "charm",
  name: "Charm Icons",
  author: "Jay Newey",
  license: "MIT",
  count: 261,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
