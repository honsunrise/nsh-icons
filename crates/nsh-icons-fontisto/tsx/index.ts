// Generated NSH module (nshm) entry for `fontisto`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fontisto";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fontisto" as const;

export const meta = {
  prefix: "fontisto",
  name: "Fontisto",
  author: "Kenan Gündoğan",
  license: "MIT",
  count: 615,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
