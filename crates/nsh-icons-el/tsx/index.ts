// Generated NSH module (nshm) entry for `el`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-el";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "el" as const;

export const meta = {
  prefix: "el",
  name: "Elusive Icons",
  author: "Team Redux",
  license: "OFL-1.1",
  count: 304,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
