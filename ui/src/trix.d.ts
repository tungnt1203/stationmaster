// Trix ships without types; this is the part the panel uses.
declare module 'trix' {
  const Trix: { config: { lang: Record<string, string> } };
  export default Trix;
}
