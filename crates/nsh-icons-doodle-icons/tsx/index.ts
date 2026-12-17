// Generated NSH module (nshm) entry for `doodle-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-doodle-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "doodle-icons" as const;

export const meta = {
  prefix: "doodle-icons",
  name: "Oreo Doodle Icons",
  author: "Nicole Tang",
  license: "MIT",
  count: 204,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
