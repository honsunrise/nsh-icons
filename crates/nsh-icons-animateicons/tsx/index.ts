// Generated NSH module (nshm) entry for `animateicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-animateicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "animateicons" as const;

export const meta = {
  prefix: "animateicons",
  name: "AnimateIcons",
  author: "Avijit Dey",
  license: "MIT",
  count: 1500,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
