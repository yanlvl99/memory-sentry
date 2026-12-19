// Minimal types for the React copy Spicetify hosts. The app bundles no React of
// its own (zero runtime dependencies); it renders with the host's copy.

export type ReactNode =
  | string
  | number
  | boolean
  | null
  | undefined
  | ReactElement
  | ReactNode[];

export interface ReactElement {
  type: unknown;
  props: Record<string, unknown>;
}

export type Component<P> = (props: P) => ReactElement;

interface HostReact {
  createElement(
    type: string | Component<never> | symbol,
    props: Record<string, unknown> | null,
    ...children: ReactNode[]
  ): ReactElement;
  Fragment: symbol;
  useState<T>(initial: T | (() => T)): [T, (next: T | ((prev: T) => T)) => void];
  useEffect(effect: () => void | (() => void), deps?: unknown[]): void;
  useRef<T>(initial: T): { current: T };
}

declare const Spicetify: { React?: HostReact } | undefined;

export const React: HostReact | null =
  typeof Spicetify !== "undefined" && Spicetify?.React ? Spicetify.React : null;

export function h(
  type: string | Component<never> | symbol,
  props: Record<string, unknown> | null,
  ...children: ReactNode[]
): ReactElement {
  if (!React) throw new Error("Spicetify React is not available.");
  return React.createElement(type, props, ...children);
}

export function useState<T>(initial: T | (() => T)): [T, (next: T | ((prev: T) => T)) => void] {
  if (!React) throw new Error("Spicetify React is not available.");
  return React.useState(initial);
}

export function useEffect(effect: () => void | (() => void), deps?: unknown[]): void {
  if (!React) throw new Error("Spicetify React is not available.");
  React.useEffect(effect, deps);
}

export function useRef<T>(initial: T): { current: T } {
  if (!React) throw new Error("Spicetify React is not available.");
  return React.useRef(initial);
}

export const Fragment: symbol = React ? React.Fragment : Symbol("fragment");
