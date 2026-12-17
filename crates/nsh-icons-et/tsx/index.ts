// Generated NSH module (nshm) entry for `et`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-et";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "et" as const;

export const meta = {
  prefix: "et",
  name: "Elegant",
  author: "Kenny Sing / Elegant Themes",
  license: "GPL-3.0-or-later",
  count: 100,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
