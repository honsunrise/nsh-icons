// Generated NSH module (nshm) entry for `cryptocurrency-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-cryptocurrency-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "cryptocurrency-color" as const;

export const meta = {
  prefix: "cryptocurrency-color",
  name: "Cryptocurrency Color Icons",
  author: "Christopher Downer",
  license: "CC0-1.0",
  count: 483,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
