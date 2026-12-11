/** What an action reported back. */
export default function Notice({ message }: { message: string }) {
  if (!message) return null;
  return (
    <p role="status" className="mb-4 rounded-md border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800">
      {message}
    </p>
  );
}
