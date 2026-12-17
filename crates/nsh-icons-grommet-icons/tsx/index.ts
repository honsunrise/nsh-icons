// Generated NSH module (nshm) entry for `grommet-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-grommet-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "grommet-icons" as const;

export const meta = {
  prefix: "grommet-icons",
  name: "Grommet Icons",
  author: "Hewlett Packard Enterprise Development LP",
  license: "Apache-2.0",
  count: 638,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
