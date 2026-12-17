// Generated NSH module (nshm) entry for `fluent-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent-color" as const;

export const meta = {
  prefix: "fluent-color",
  name: "Fluent UI System Icons Color",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 890,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
