import { el, entry, link, message, required } from '../app/ui';
import { api } from '../lib/api';
import {
  account,
  days,
  duration,
  externalLink,
  feedback,
  rateRange,
  signIn,
  terms,
} from './shared';
import type { Account, Listing, Membership } from './shared';

const query = new URLSearchParams(location.search);
const directory = required('#directory');
const results = required('#rc-results');

async function browse() {
  const search = query.get('q')?.trim() ?? '';
  const page = Number(query.get('page'));
  const index = Number.isSafeInteger(page) && page > 0 ? page : 0;
  required<HTMLInputElement>('input[name=q]').value = search;
  const params = new URLSearchParams({ q: search, page: String(index) });
  const rows = await api<Listing[]>('/api/directory?' + params);
  if (!rows.length) {
    results.append(
      el(
        'div',
        'rc-soft rc-stack',
        el(
          'h2',
          '',
          search || index ? 'No matching programs' : 'No programs are open for applications',
        ),
        search || index
          ? link('Show all programs', '/programs')
          : el('p', '', 'If you have an invitation, use the link in it to join the program.'),
      ),
    );
    return;
  }
  for (const program of rows.slice(0, 24)) {
    const url = '/programs/' + encodeURIComponent(program.slug);
    const details = el(
      'div',
      'rc-stack',
      el('h2', '', link(program.name, url)),
      el('p', 'rc-muted', program.description || program.website),
      el('small', 'rc-muted', days(program.cookie_days) + ' to refer a sale'),
    );
    results.append(
      el(
        'article',
        'rc-listing',
        details,
        el(
          'div',
          'rc-rate',
          el('strong', '', rateRange(program)),
          el('small', 'rc-muted', duration(program)),
        ),
        link('View terms', url, 'button secondary'),
      ),
    );
  }
  const destination = (n: number) =>
    '/programs?' + new URLSearchParams({ q: search, page: String(n) });
  if (index || rows.length > 24) {
    results.append(
      el(
        'nav',
        'rc-row',
        index > 0 && link('Previous', destination(index - 1)),
        rows.length > 24 && link('Next', destination(index + 1)),
      ),
    );
  }
}

function application(program: Listing, user: Account) {
  const description = el('textarea', '');
  description.name = 'application';
  description.rows = 4;
  description.maxLength = 2000;
  const consent = el('input', '');
  consent.type = 'checkbox';
  consent.required = true;
  const submit = el('button', 'button', program.auto_approve ? 'Join program' : 'Send application');
  submit.type = 'submit';
  const notice = feedback();
  const form = el(
    'form',
    'rc-stack',
    el(
      'p',
      'rc-muted',
      'The program owner will receive your name and email address (' + user.email + ').',
    ),
    el('label', '', 'How will you promote this program? (optional)', description),
    el('label', 'rc-check', consent, 'I agree to the program terms.'),
    submit,
    notice,
  );
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (submit.disabled) return;
    submit.disabled = true;
    notice.textContent = '';
    try {
      const partner = await api<Membership>(
        '/api/directory/' + encodeURIComponent(program.slug) + '/apply',
        'POST',
        {
          application: entry(new FormData(form), 'application'),
          terms: program.terms,
          accept_terms: consent.checked,
        },
      );
      location.assign('/partners?id=' + encodeURIComponent(partner.id));
    } catch (failure) {
      notice.textContent = message(failure);
      submit.disabled = false;
    }
  });
  return form;
}

async function showProgram(slug: string) {
  const [program, user] = await Promise.all([
    api<Listing>('/api/directory/' + encodeURIComponent(slug)),
    account(),
  ]);
  document.title = program.name + ' affiliate program | Refercent';
  directory.replaceChildren(
    link('All programs', '/programs'),
    el(
      'header',
      'rc-intro',
      el('h1', '', program.name),
      program.description && el('p', '', program.description),
      externalLink(program.website, program.website),
    ),
    terms(program),
    el(
      'section',
      'rc-section',
      el('h2', '', program.auto_approve ? 'Join this program' : 'Apply to this program'),
      user ? application(program, user) : signIn(),
    ),
  );
}

const slug = query.get('program');
(slug ? showProgram(slug) : browse()).catch((failure) => {
  results.replaceChildren(el('p', 'rc-note', message(failure)), link('All programs', '/programs'));
});
