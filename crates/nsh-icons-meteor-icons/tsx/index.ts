// Generated NSH module (nshm) entry for `meteor-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-meteor-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "meteor-icons" as const;

export const meta = {
  prefix: "meteor-icons",
  name: "Meteor Icons",
  author: "zkreations",
  license: "MIT",
  count: 525,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
