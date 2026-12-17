// Generated NSH module (nshm) entry for `qlementine-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-qlementine-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "qlementine-icons" as const;

export const meta = {
  prefix: "qlementine-icons",
  name: "Qlementine Icons",
  author: "Olivier Cléro",
  license: "MIT",
  count: 905,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
