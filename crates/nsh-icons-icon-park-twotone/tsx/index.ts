// Generated NSH module (nshm) entry for `icon-park-twotone`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-icon-park-twotone";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "icon-park-twotone" as const;

export const meta = {
  prefix: "icon-park-twotone",
  name: "IconPark Two Tone",
  author: "ByteDance",
  license: "Apache-2.0",
  count: 2658,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
