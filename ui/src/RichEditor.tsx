import Trix from 'trix';
import 'trix/dist/trix.css';
import './rich-editor.css';
import { useEffect, useRef } from 'react';
import { t } from './i18n';

/** The toolbar's tooltips, under the names Trix gives them. */
const TOOLS = [
  'bold', 'italic', 'strike', 'link', 'unlink', 'heading1', 'quote', 'code', 'bullets', 'numbers',
  'outdent', 'indent', 'undo', 'redo', 'urlPlaceholder',
];

type Props = { id: string; value: string; onChange: (html: string) => void };

/**
 * A toolbar over formatted text. Loaded only when a form needs it, and drawn
 * once: afterwards the editor holds the value and reports each change.
 */
export default function RichEditor({ id, value, onChange }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const latest = useRef(onChange);
  latest.current = onChange;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Read when the toolbar is built, so set it first.
    for (const tool of TOOLS) Trix.config.lang[tool] = t(`editor.${tool}`);

    const input = document.createElement('input');
    input.type = 'hidden';
    input.id = `${id}-html`;
    input.value = value;
    const editor = document.createElement('trix-editor');
    editor.id = id;
    editor.setAttribute('input', input.id);
    editor.className = 'trix-content';
    editor.addEventListener('trix-change', () => latest.current(input.value));
    // Files have nowhere to go: refuse them, dropped or pasted.
    editor.addEventListener('trix-file-accept', (e) => e.preventDefault());
    el.append(input, editor);
    return () => el.replaceChildren();
  }, []);

  return <div ref={ref} />;
}
