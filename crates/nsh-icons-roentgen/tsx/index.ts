// Generated NSH module (nshm) entry for `roentgen`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-roentgen";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "roentgen" as const;

export const meta = {
  prefix: "roentgen",
  name: "Röntgen",
  author: "Sergey Vartanov",
  license: "CC-BY-4.0",
  count: 574,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
