// Generated NSH module (nshm) entry for `codicon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-codicon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "codicon" as const;

export const meta = {
  prefix: "codicon",
  name: "VS Code Codicons",
  author: "Microsoft Corporation",
  license: "CC-BY-4.0",
  count: 766,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
