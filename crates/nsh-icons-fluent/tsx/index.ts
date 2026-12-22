// Generated NSH module (nshm) entry for `fluent`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent" as const;

export const meta = {
  prefix: "fluent",
  name: "Fluent UI System Icons",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 20363,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
