// Generated NSH module (nshm) entry for `pajamas`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-pajamas";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "pajamas" as const;

export const meta = {
  prefix: "pajamas",
  name: "Gitlab SVGs",
  author: "GitLab Inc.",
  license: "MIT",
  count: 515,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
