export interface SelectOption {
  value: string;
  label: string;
  /** Render the option (and the trigger when selected) in muted italic, for a choice that stands for none, e.g. "No board". */
  italic?: boolean;
  /** Said on hover over the option, e.g. what an agent does. */
  title?: string;
}
