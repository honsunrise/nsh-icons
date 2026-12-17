// Generated NSH module (nshm) entry for `foundation`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-foundation";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "foundation" as const;

export const meta = {
  prefix: "foundation",
  name: "Foundation",
  author: "Zurb",
  license: "MIT",
  count: 150,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
