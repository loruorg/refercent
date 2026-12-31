export const apiBase = new URL(import.meta.env.PUBLIC_API_URL || location.origin).origin;
export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}
export async function api<T>(path: string, method = 'GET', body?: unknown): Promise<T> {
  if (!path.startsWith('/api/')) throw new Error('Unknown API path.');
  const response = await fetch(apiBase + path, {
    credentials: 'include',
    method,
    headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) {
    const failure: unknown = await response.json().catch(() => null);
    const message =
      failure &&
      typeof failure === 'object' &&
      'error' in failure &&
      typeof failure.error === 'string'
        ? failure.error
        : 'Check the request and try again.';
    throw new ApiError(response.status, message);
  }
  return response.status === 204 ? (undefined as T) : response.json();
}
