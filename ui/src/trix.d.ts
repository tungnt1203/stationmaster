// Trix ships without types; this is the part the panel uses.
declare module 'trix' {
  const Trix: {
    config: {
      lang: Record<string, string>;
      attachments: { preview: { caption: { name: boolean; size: boolean } } };
    };
  };
  export type Attachment = {
    file?: File;
    setAttributes: (attributes: { url: string }) => void;
    remove: () => void;
  };
  export default Trix;
}
