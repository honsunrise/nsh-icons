// Generated NSH module (nshm) entry for `withicons-bento`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-withicons-bento";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "withicons-bento" as const;

export const meta = {
  prefix: "withicons-bento",
  name: "Withicons Bento",
  author: "with icons contributors (Evergrow)",
  license: "MIT",
  count: 1000,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
