// Generated NSH module (nshm) entry for `fluent-emoji`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fluent-emoji";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fluent-emoji" as const;

export const meta = {
  prefix: "fluent-emoji",
  name: "Fluent Emoji",
  author: "Microsoft Corporation",
  license: "MIT",
  count: 3145,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
