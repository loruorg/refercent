const uuid = { type: 'string', format: 'uuid' };
const scope = { program_id: uuid, partner_id: uuid };
const integer = (minimum, maximum) => ({ type: 'integer', minimum, maximum });
const page = { ...scope, limit: integer(1, 1000), offset: integer(0, Number.MAX_SAFE_INTEGER) };

function endpoint(path, description, properties = {}, required = []) {
  return {
    path, description,
    inputSchema: { type: 'object', properties, required, additionalProperties: false },
  };
}

const endpoints = {
  programs: endpoint('programs', 'List programs with commission rules and currencies.'),
  partners: endpoint('partners', 'List partner IDs, names, codes and status.'),
  report: endpoint('report', 'Read daily totals and partner performance for one currency.', {
    ...scope, days: integer(1, 366), currency: { type: 'string', pattern: '^[A-Z]{3}$' },
  }),
  balances: endpoint('balances', 'Read pending, held, payable and paid commissions.', page),
  sales: endpoint('conversions', 'Find sales by order ID, sale ID, click ID or partner code.', {
    ...page, q: { type: 'string', minLength: 1, maxLength: 255 },
  }),
  sale: endpoint('conversions', 'Read one sale with attribution evidence and ledger entries.', { id: uuid }, ['id']),
};

export const tools = Object.entries(endpoints).map(([name, { description, inputSchema }]) => ({
  name, description, inputSchema,
  annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
}));

export class InputError extends Error {}
class ServiceError extends Error {}
export function message(error) {
  return error instanceof InputError || error instanceof ServiceError
    ? error.message : 'Cannot read Refercent. Check API_URL and the connection.';
}

export function validate(name, args, cli = false) {
  if (typeof name !== 'string' || !Object.hasOwn(endpoints, name)) {
    throw new InputError('Choose a tool from ' + Object.keys(endpoints).join(', ') + '.');
  }
  const { properties, required } = endpoints[name].inputSchema;
  if (!args || typeof args !== 'object' || Array.isArray(args) ||
      Object.keys(args).some(k => !Object.hasOwn(properties, k))) {
    throw new InputError(Object.keys(properties).length
      ? 'Allowed arguments are ' + Object.keys(properties).join(', ') + '.'
      : 'This tool accepts no arguments.');
  }
  const fields = {};
  for (const [key, spec] of Object.entries(properties)) {
    if (!Object.hasOwn(args, key)) {
      if (required.includes(key)) throw new InputError('Supply ' + key + '.');
      continue;
    }
    let value = args[key];
    if (spec.type === 'integer') {
      if (cli && /^\d+$/.test(value)) value = Number(value);
      if (!Number.isSafeInteger(value) || value < spec.minimum || value > spec.maximum) {
        throw new InputError('Use an integer from ' + spec.minimum + ' to ' + spec.maximum + ' for ' + key + '.');
      }
    } else if (typeof value !== 'string' || !value.trim() || /[\x00-\x1f\x7f]/.test(value) ||
        (spec.maxLength && Buffer.byteLength(value) > spec.maxLength) ||
        (spec.pattern && !new RegExp(spec.pattern).test(value)) ||
        (spec.format === 'uuid' && !/^[a-f\d]{8}(?:-[a-f\d]{4}){3}-[a-f\d]{12}$/i.test(value))) {
      throw new InputError('Check ' + key + ' against the tool schema.');
    }
    fields[key] = value;
  }
  return fields;
}

function apiOrigin(raw) {
  const bad = new InputError('Set API_URL to an HTTPS origin or an HTTP loopback origin.');
  if (!URL.canParse(raw)) throw bad;
  const url = new URL(raw);
  const local = url.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
  if ((!local && url.protocol !== 'https:') || ![url.origin, url.origin + '/'].includes(raw)) throw bad;
  return url.origin;
}

const omit = /^(email|notes|application|payout_address|password|password_hash|token|secret|api_key|authorization|cookie)$/i;

export async function read(name, args, signal, cli = false) {
  const fields = validate(name, args, cli);
  const origin = apiOrigin(process.env.API_URL ?? 'https://api.refercent.com');
  const key = process.env.REFERCENT_API_KEY;
  if (!key || !/^[A-Za-z0-9_-]+$/.test(key)) {
    throw new InputError('Create an API key in Integrations and set REFERCENT_API_KEY.');
  }
  const url = new URL('/api/' + endpoints[name].path, origin);
  if (name === 'sale') url.pathname += '/' + fields.id;
  else url.search = new URLSearchParams(fields).toString();
  const timeout = AbortSignal.timeout(15000);
  const response = await fetch(url, {
    method: 'GET', redirect: 'error', credentials: 'omit',
    signal: signal ? AbortSignal.any([timeout, signal]) : timeout,
    headers: { Authorization: 'Bearer ' + key, Accept: 'application/json' },
  });
  if (!response.ok || new URL(response.url).origin !== origin ||
      !/^application\/json\b/i.test(response.headers.get('content-type') || '')) {
    await response.body?.cancel();
    const advice = {
      401: 'Check REFERCENT_API_KEY.', 403: 'Check workspace access.',
      404: 'Check the record ID and API_URL.', 429: 'Wait before the next request.',
    };
    throw new ServiceError('Refercent returned HTTP ' + response.status + '. ' +
      (advice[response.status] ?? 'Check the API and request fields.'));
  }
  const data = JSON.parse(await response.text(), (field, value, context) => {
    if (omit.test(field)) return undefined;
    if (typeof value === 'string') return value.replaceAll(key, '[redacted]');
    // A large ledger total must never round to a different integer.
    if (typeof value === 'number' && !Number.isSafeInteger(value)) return context.source;
    return value;
  });
  if (!data || typeof data !== 'object' || JSON.stringify(data).includes(key)) {
    throw new ServiceError('Unexpected response. Check the Refercent server.');
  }
  return data;
}
