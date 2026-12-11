// A list's search, filters, sorting and page live in the address, so a reload
// or a shared link shows the same thing.

/** Where each resource's list was last left. */
const left: Record<string, string> = {};

/** The address to go back to that list. */
export const listPage = (resource: string) => left[resource] ?? `#/${resource}`;

/** What the address asks the list to show. */
export const readList = () => new URLSearchParams(location.hash.split('?')[1] ?? '');

/** Put what the list shows in the address, without adding to the browser's history. */
export function writeList(resource: string, params: URLSearchParams) {
  const query = params.toString();
  left[resource] = `#/${resource}${query ? `?${query}` : ''}`;
  history.replaceState(null, '', left[resource]);
}
