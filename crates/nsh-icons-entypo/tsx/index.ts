// Generated NSH module (nshm) entry for `entypo`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-entypo";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "entypo" as const;

export const meta = {
  prefix: "entypo",
  name: "Entypo+",
  author: "Daniel Bruce (Entypo+)",
  license: "CC-BY-SA-4.0",
  count: 336,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
