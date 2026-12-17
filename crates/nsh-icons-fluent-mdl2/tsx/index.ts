// Generated NSH module (nshm) entry for `fluent-mdl2`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent-mdl2";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent-mdl2" as const;

export const meta = {
  prefix: "fluent-mdl2",
  name: "Fluent UI MDL2 Icons",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 1736,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
