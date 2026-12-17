// Generated NSH module (nshm) entry for `dinkie-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-dinkie-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "dinkie-icons" as const;

export const meta = {
  prefix: "dinkie-icons",
  name: "Dinkie Icons",
  author: "atelierAnchor",
  license: "MIT",
  count: 1198,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
