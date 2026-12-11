import { chosenLocale } from './i18n';

export type Kind = 'text' | 'textarea' | 'number' | 'boolean' | 'select' | 'datetime' | 'belongs_to' | 'computed' | 'date' | 'email' | 'password' | 'json' | 'many_to_many' | 'file' | 'rich_text';

export type Field = {
  /** A `rich_text` field that pictures can be put into. */
  pictures: boolean;
  key: string;
  label: string;
  kind: Kind;
  options: { value: string; label: string }[];
  target: { resource: string; display: string } | null;
  required: boolean;
  readonly: boolean;
  sortable: boolean;
  searchable: boolean;
  filterable: boolean;
  on_index: boolean;
  on_show: boolean;
  on_form: boolean;
  help: string | null;
  placeholder: string | null;
  default: unknown;
  /** Index into the resource's sections. */
  section: number | null;
  /** Drawn by the app's own script, registered under this name. */
  component: string | null;
};

export type HasMany = { resource: string; key: string };
export type CustomAction = { key: string; label: string; confirm: boolean; fields: Field[] };
/** A filter the app wrote. Without choices, the user types the value. */
export type CustomFilter = { key: string; label: string; choices: { value: string; label: string }[] | null };
export type Resource = {
  name: string;
  label: string;
  /** The menu heading it sits under. */
  group: string | null;
  icon: string | null;
  fields: Field[];
  /** Panels and tabs that group the fields. */
  sections: { label: string; tab: boolean }[];
  has_many: HasMany[];
  scopes: { key: string; label: string }[];
  filters: CustomFilter[];
  /** Whether the list can be downloaded as CSV. */
  exportable: boolean;
  /** The order the list starts in. */
  sort: { key: string; descending: boolean };
  per_page: number;
  page_sizes: number[];
  /** Whether records show who changed them. */
  history: boolean;
  /** Whether deleting moves records to a trash. */
  trash: boolean;
  /** The fields this user may change on many records at once. */
  bulk: string[];
  /** The custom actions this user may run. */
  actions: CustomAction[];
  /** What the signed-in user may do besides reading. */
  can: { create: boolean; update: boolean; delete: boolean };
};
/** A page of the app's own. */
export type Page = { key: string; label: string; group: string | null; icon: string | null };
export type Meta = { title: string; resources: Resource[]; pages: Page[]; dashboard: boolean; search: boolean };
export type Bar = { label: string; value: number };
export type Card = { key: string; label: string; error?: string; data?: { value?: unknown; bars?: Bar[] } };
/** A record's primary key: a number, or a UUID as text. */
export type Id = number | string;
export type Row = {
  id: Id;
  /** A name per foreign key; a list of them for a many-to-many. */
  _labels?: Record<string, string | string[]>;
  /** What to call the record, if its resource names a column for that. */
  _title?: unknown;
  /** Which version this is, if its resource notices edit conflicts. */
  _version?: unknown;
  /** What the user may do with this record, if that differs between records. */
  _can?: { update: boolean; delete: boolean; restore?: boolean; actions: string[] };
  /** Set on a record that's in the trash. */
  _trashed?: boolean;
} & Record<string, unknown>;
export type Choice = { id: Id; label: string };
export type List = { rows: Row[]; total: number; page: number; total_pages: number };

const TOKEN = 'stationmaster_token';
export const session = {
  get: () => localStorage.getItem(TOKEN),
  set: (token: string) => localStorage.setItem(TOKEN, token),
  clear: () => localStorage.removeItem(TOKEN),
};

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
    /** Messages per field, for validation failures. */
    readonly fields: Record<string, string> = {},
  ) {
    super(message);
  }
}

/** `fetch` as the signed-in user, throwing an [`ApiError`] on failure. */
async function send(url: string, init: RequestInit, type: string): Promise<Response> {
  const token = session.get();
  const chosen = chosenLocale();
  const res = await fetch(url, {
    ...init,
    headers: {
      'Content-Type': type,
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
      ...(chosen ? { 'X-Locale': chosen } : {}),
    },
  });
  if (!res.ok) {
    const data = await res.json().catch(() => null);
    throw new ApiError(data?.message ?? `HTTP ${res.status}`, res.status, data?.errors);
  }
  return res;
}

export async function request<T>(url: string, method = 'GET', body?: unknown): Promise<T> {
  const init = { method, body: body === undefined ? undefined : JSON.stringify(body) };
  const res = await send(url, init, 'application/json');
  return res.status === 204 ? (undefined as T) : res.json();
}

/** Store a file, returning the path to save in the record. */
export async function upload(url: string, file: File): Promise<string> {
  const target = `${url}?${new URLSearchParams({ filename: file.name })}`;
  const res = await send(target, { method: 'POST', body: file }, 'application/octet-stream');
  return (await res.json()).path;
}

export const blobOf = async (url: string) => (await send(url, {}, 'application/json')).blob();

/** Save a file to the user's computer. A plain link couldn't send the token. */
export async function download(url: string, filename: string) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(await blobOf(url));
  link.download = filename;
  link.click();
  URL.revokeObjectURL(link.href);
}

export const fileName = (path: string) => path.split('/').pop() ?? path;

/** An id short enough to read: a UUID's first part says which record it is. */
export const shortId = (id: Id) => (typeof id === 'string' && id.length === 36 ? id.slice(0, 8) : String(id));

/** The record's title, else `Products #12`. */
export const titleOf = (resource: Resource, id: Id, row?: Row) =>
  row?._title ? String(row._title) : `${resource.label} #${shortId(id)}`;

export const endpoint = (resource: Resource, id?: Id) =>
  `/admin/api/resources/${resource.name}${id === undefined ? '' : `/${id}`}`;
