// Generated NSH module (nshm) entry for `vaadin`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-vaadin";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "vaadin" as const;

export const meta = {
  prefix: "vaadin",
  name: "Vaadin Icons",
  author: "Vaadin Ltd",
  license: "CC-BY-4.0",
  count: 636,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
