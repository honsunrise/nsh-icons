// Generated NSH module (nshm) entry for `bi`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bi";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bi" as const;

export const meta = {
  prefix: "bi",
  name: "Bootstrap Icons",
  author: "The Bootstrap Authors",
  license: "MIT",
  count: 2078,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
