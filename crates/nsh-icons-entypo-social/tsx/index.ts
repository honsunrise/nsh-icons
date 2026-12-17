// Generated NSH module (nshm) entry for `entypo-social`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-entypo-social";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "entypo-social" as const;

export const meta = {
  prefix: "entypo-social",
  name: "Entypo+ Social",
  author: "Daniel Bruce (Entypo+)",
  license: "CC-BY-SA-4.0",
  count: 75,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
