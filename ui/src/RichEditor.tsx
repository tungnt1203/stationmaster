import Trix from 'trix';
import 'trix/dist/trix.css';
import './rich-editor.css';
import { useEffect, useRef } from 'react';
import { upload } from './api';
import { t } from './i18n';
import type { Attachment } from 'trix';

/** The toolbar's tooltips, under the names Trix gives them. */
const TOOLS = [
  'bold', 'italic', 'strike', 'link', 'unlink', 'heading1', 'quote', 'code', 'bullets', 'numbers',
  'outdent', 'indent', 'undo', 'redo', 'urlPlaceholder', 'attachFiles',
];

const PICTURES = ['image/gif', 'image/jpeg', 'image/png', 'image/webp'];
const MAX_BYTES = 10 * 1024 * 1024;

type Props = {
  id: string;
  value: string;
  onChange: (html: string) => void;
  /** Where to send pictures, if the field takes them. */
  uploadUrl?: string;
  /** Told when an upload starts and ends, so the form can wait for it. */
  onBusy?: (busy: boolean) => void;
  onError: (e: unknown) => void;
};

/**
 * A toolbar over formatted text. Loaded only when a form needs it, and drawn
 * once: afterwards the editor holds the value and reports each change.
 */
export default function RichEditor(props: Props) {
  const { id, value, uploadUrl } = props;
  const ref = useRef<HTMLDivElement>(null);
  // The listeners are added once, so they look up the newest callbacks.
  const latest = useRef(props);
  latest.current = props;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Read when the toolbar is built, so set it first.
    for (const tool of TOOLS) Trix.config.lang[tool] = t(`editor.${tool}`);
    // Captions aren't saved, so don't fill them with the file's name and size.
    Trix.config.attachments.preview.caption = { name: false, size: false };

    const input = document.createElement('input');
    input.type = 'hidden';
    input.id = `${id}-html`;
    input.value = value;
    const editor = document.createElement('trix-editor');
    editor.id = id;
    editor.setAttribute('input', input.id);
    editor.className = 'trix-content';
    editor.addEventListener('trix-change', () => latest.current.onChange(input.value));
    // Dropped, pasted and picked files all pass through here.
    editor.addEventListener('trix-file-accept', (event) => {
      const { file } = event as Event & { file: File };
      const picture = uploadUrl && PICTURES.includes(file.type);
      if (picture && file.size <= MAX_BYTES) return;
      event.preventDefault();
      if (uploadUrl) latest.current.onError(new Error(t(picture ? 'editor.tooBig' : 'errors.not_a_picture')));
    });
    editor.addEventListener('trix-attachment-add', (event) => {
      const { attachment } = event as Event & { attachment: Attachment };
      // One that's already uploaded, such as after an undo, has no file.
      if (!uploadUrl || !attachment.file) return;
      latest.current.onBusy?.(true);
      upload(uploadUrl, attachment.file)
        .then((url) => attachment.setAttributes({ url }))
        .catch((e) => {
          attachment.remove();
          latest.current.onError(e);
        })
        .finally(() => latest.current.onBusy?.(false));
    });
    el.append(input, editor);
    return () => el.replaceChildren();
  }, []);

  return <div ref={ref} className={uploadUrl ? 'takes-pictures' : undefined} />;
}
