// Generated NSH module (nshm) entry for `arcticons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-arcticons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "arcticons" as const;

export const meta = {
  prefix: "arcticons",
  name: "Arcticons",
  author: "Donnnno",
  license: "CC-BY-SA-4.0",
  count: 15476,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
