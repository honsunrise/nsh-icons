// Generated NSH module (nshm) entry for `icon-park-outline`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-icon-park-outline";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "icon-park-outline" as const;

export const meta = {
  prefix: "icon-park-outline",
  name: "IconPark Outline",
  author: "ByteDance",
  license: "Apache-2.0",
  count: 2658,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
