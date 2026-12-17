// Generated NSH module (nshm) entry for `withicons-gothic`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-gothic";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-gothic" as const;

export const meta = {
  prefix: "withicons-gothic",
  name: "Withicons Gothic",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
