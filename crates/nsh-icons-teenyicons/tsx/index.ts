// Generated NSH module (nshm) entry for `teenyicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-teenyicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "teenyicons" as const;

export const meta = {
  prefix: "teenyicons",
  name: "Teenyicons",
  author: "Anja van Staden / smhmd",
  license: "MIT",
  count: 1200,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
