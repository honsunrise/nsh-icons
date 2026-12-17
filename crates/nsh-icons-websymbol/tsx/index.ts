// Generated NSH module (nshm) entry for `websymbol`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-websymbol";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "websymbol" as const;

export const meta = {
  prefix: "websymbol",
  name: "Web Symbols Liga",
  author: "Just Be Nice studio (Igor Kiselev)",
  license: "OFL-1.1",
  count: 159,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
