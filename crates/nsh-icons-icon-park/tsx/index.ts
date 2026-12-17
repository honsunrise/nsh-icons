// Generated NSH module (nshm) entry for `icon-park`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-icon-park";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "icon-park" as const;

export const meta = {
  prefix: "icon-park",
  name: "IconPark",
  author: "ByteDance",
  license: "Apache-2.0",
  count: 2658,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
