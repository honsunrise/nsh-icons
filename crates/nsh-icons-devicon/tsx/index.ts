// Generated NSH module (nshm) entry for `devicon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-devicon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "devicon" as const;

export const meta = {
  prefix: "devicon",
  name: "Devicon",
  author: "konpa",
  license: "MIT",
  count: 2120,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
