// Generated NSH module (nshm) entry for `line-md`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-line-md";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "line-md" as const;

export const meta = {
  prefix: "line-md",
  name: "Line MD",
  author: "Vjacheslav Trushkin",
  license: "MIT",
  count: 1222,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
