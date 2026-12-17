// Generated NSH module (nshm) entry for `devicon-plain`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-devicon-plain";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "devicon-plain" as const;

export const meta = {
  prefix: "devicon-plain",
  name: "Devicon Plain",
  author: "konpa",
  license: "MIT",
  count: 781,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
