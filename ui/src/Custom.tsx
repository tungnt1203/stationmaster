import { type ReactNode, useEffect, useRef, useState } from 'react';
import type { Field, Row } from './api';

/** What an app registers with `stationmaster.field(name, ...)`. */
export type Component = {
  show?: (el: HTMLElement, value: unknown, info: { field: Field; record: Row }) => void;
  edit?: (el: HTMLElement, value: unknown, onChange: (value: unknown) => void, info: { field: Field }) => void;
};

/** What an app registers with `stationmaster.page(key, ...)`. */
export type PageComponent = {
  /** May return a function to call when the page is left or drawn again. */
  render: (
    el: HTMLElement,
    data: unknown,
    info: { reload: (params?: Record<string, string>) => void },
  ) => void | (() => void);
};

declare global {
  interface Window {
    stationmaster?: { fields: Record<string, Component>; pages: Record<string, PageComponent> };
  }
}

export const componentFor = (field: Field): Component | undefined =>
  field.component ? window.stationmaster?.fields[field.component] : undefined;

type Props = {
  /** Fill the element. Runs again only when `redraw` changes. */
  draw: (el: HTMLElement) => void;
  redraw: unknown;
  /** Shown instead if `draw` throws. */
  fallback: ReactNode;
};

/** An element the app's own code draws into. */
export default function Custom({ draw, redraw, fallback }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    try {
      draw(el);
    } catch (error) {
      console.error(error);
      setFailed(true);
    }
    return () => el.replaceChildren();
  }, [redraw]);

  return failed ? <>{fallback}</> : <div ref={ref} />;
}
