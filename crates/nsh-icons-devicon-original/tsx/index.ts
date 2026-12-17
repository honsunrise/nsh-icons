// Generated NSH module (nshm) entry for `devicon-original`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-devicon-original";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "devicon-original" as const;

export const meta = {
  prefix: "devicon-original",
  name: "Devicon Original",
  author: "konpa",
  license: "MIT",
  count: 1067,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
