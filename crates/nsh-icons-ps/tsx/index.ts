// Generated NSH module (nshm) entry for `ps`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ps";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ps" as const;

export const meta = {
  prefix: "ps",
  name: "PrestaShop Icon Font",
  author: "PrestaShop",
  license: "CC-BY-NC-4.0",
  count: 479,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
