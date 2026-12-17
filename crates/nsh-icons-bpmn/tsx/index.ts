// Generated NSH module (nshm) entry for `bpmn`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bpmn";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bpmn" as const;

export const meta = {
  prefix: "bpmn",
  name: "BPMN",
  author: "Camunda Services GmbH",
  license: "OFL-1.1",
  count: 109,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
