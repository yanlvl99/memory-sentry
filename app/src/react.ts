// Types for the React copy Spicetify hosts; the bundle ships no React.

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

type Component<P> = (props: P) => ReactElement;

interface HostReact {
  createElement(
    type: string | Component<never> | symbol,
    props: Record<string, unknown> | null,
    ...children: ReactNode[]
  ): ReactElement;
  Fragment: symbol;
  useState<T>(initial: T | (() => T)): [T, (next: T | ((prev: T) => T)) => void];
  useEffect(effect: () => void | (() => void), deps?: unknown[]): void;
  useLayoutEffect(effect: () => void | (() => void), deps?: unknown[]): void;
  useRef<T>(initial: T): { current: T };
}

declare const Spicetify: { React?: HostReact; showNotification?: (text: string, isError?: boolean, msTimeout?: number) => void } | undefined;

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

export function useLayoutEffect(effect: () => void | (() => void), deps?: unknown[]): void {
  if (!React) throw new Error("Spicetify React is not available.");
  React.useLayoutEffect(effect, deps);
}

export function useRef<T>(initial: T): { current: T } {
  if (!React) throw new Error("Spicetify React is not available.");
  return React.useRef(initial);
}

export const Fragment: symbol = React ? React.Fragment : Symbol("fragment");

export function notify(text: string, isError = false): void {
  if (typeof Spicetify !== "undefined") Spicetify?.showNotification?.(text, isError, isError ? 8000 : 4000);
}
