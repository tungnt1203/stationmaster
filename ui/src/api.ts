import { chosenLocale } from './i18n';

export type Kind = 'text' | 'textarea' | 'number' | 'boolean' | 'select' | 'datetime' | 'belongs_to' | 'computed' | 'date' | 'email' | 'password' | 'json';

export type Field = {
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
};

export type HasMany = { resource: string; key: string };
export type CustomAction = { key: string; label: string; confirm: boolean; fields: Field[] };
export type Resource = {
  name: string;
  label: string;
  /** The menu heading it sits under. */
  group: string | null;
  icon: string | null;
  fields: Field[];
  has_many: HasMany[];
  scopes: { key: string; label: string }[];
  /** The custom actions this user may run. */
  actions: CustomAction[];
  /** What the signed-in user may do besides reading. */
  can: { create: boolean; update: boolean; delete: boolean };
};
export type Meta = { title: string; resources: Resource[]; dashboard: boolean };
export type Bar = { label: string; value: number };
export type Card = { key: string; label: string; error?: string; data?: { value?: unknown; bars?: Bar[] } };
export type Row = {
  id: number;
  _labels?: Record<string, string>;
  /** What to call the record, if its resource names a column for that. */
  _title?: unknown;
} & Record<string, unknown>;
export type Choice = { id: number; label: string };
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

export async function request<T>(url: string, method = 'GET', body?: unknown): Promise<T> {
  const token = session.get();
  const chosen = chosenLocale();
  const res = await fetch(url, {
    method,
    body: body === undefined ? undefined : JSON.stringify(body),
    headers: {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
      ...(chosen ? { 'X-Locale': chosen } : {}),
    },
  });
  if (!res.ok) {
    const data = await res.json().catch(() => null);
    throw new ApiError(data?.message ?? `HTTP ${res.status}`, res.status, data?.errors);
  }
  return res.status === 204 ? (undefined as T) : res.json();
}

/** The record's title, else `Products #12`. */
export const titleOf = (resource: Resource, id: number | string, row?: Row) =>
  row?._title ? String(row._title) : `${resource.label} #${id}`;

export const endpoint = (resource: Resource, id?: number | string) =>
  `/admin/api/resources/${resource.name}${id === undefined ? '' : `/${id}`}`;
