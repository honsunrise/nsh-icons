// Generated NSH module (nshm) entry for `si`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-si";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "si" as const;

export const meta = {
  prefix: "si",
  name: "Sargam Icons",
  author: "Abhimanyu Rana (@planetabhi)",
  license: "MIT",
  count: 1299,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
