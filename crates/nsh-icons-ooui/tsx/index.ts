// Generated NSH module (nshm) entry for `ooui`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ooui";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ooui" as const;

export const meta = {
  prefix: "ooui",
  name: "OOUI Icons",
  author: "OOUI Team and other contributors",
  license: "MIT",
  count: 421,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
