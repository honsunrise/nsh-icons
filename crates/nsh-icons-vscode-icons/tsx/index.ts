// Generated NSH module (nshm) entry for `vscode-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-vscode-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "vscode-icons" as const;

export const meta = {
  prefix: "vscode-icons",
  name: "VSCode Icons",
  author: "Roberto Huertas and contributors",
  license: "CC-BY-SA-4.0",
  count: 1664,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
