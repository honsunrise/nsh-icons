// Generated NSH module (nshm) entry for `oui`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-oui";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "oui" as const;

export const meta = {
  prefix: "oui",
  name: "OpenSearch UI Icons",
  author: "OpenSearch Contributors",
  license: "Apache-2.0",
  count: 505,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
