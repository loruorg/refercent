import { api } from '../lib/api';
import type { Role, View } from './model';
import { grid } from './grid';
import {
  blank,
  button,
  choose,
  copyText,
  edit,
  el,
  entry,
  field,
  heading,
  hint,
  modal,
  section,
  stamp,
  words,
} from './ui';

interface Member {
  user_id: string;
  name: string;
  email: string;
  role: Role;
}
interface Invitation {
  id: string;
  email: string;
  role: Role;
  expires_at: string;
}

const pending = 'refercent.team-invite';

export function captureTeamInvitation() {
  const token = new URLSearchParams(location.hash.slice(1)).get('team-invite');
  if (token === null) return false;
  history.replaceState(null, '', location.pathname + location.search);
  sessionStorage.setItem(pending, token);
  return true;
}

export function offerTeamInvitation(email: string) {
  const token = sessionStorage.getItem(pending);
  if (!token) return;
  const signOut = button('Use another account', async () => {
    await api('/api/logout', 'POST', {});
    location.replace('/app?mode=login');
  });
  const form = edit(
    'Team invitation',
    [
      hint(
        'Accept this invitation only if you know the sender. You are signed in as ' + email + '.',
      ),
      signOut,
    ],
    'Accept invitation',
    async () => {
      const { workspace_id } = await api<{ workspace_id: string }>('/api/team/claim', 'POST', {
        token,
      });
      sessionStorage.removeItem(pending);
      await api('/api/switch', 'POST', { workspace_id });
      history.replaceState(null, '', '/app#overview');
      location.reload();
    },
  );
  form
    .closest('dialog')
    ?.addEventListener('close', () => sessionStorage.removeItem(pending), { once: true });
}

function invite(view: View, member?: Member) {
  edit(
    member ? 'Change role' : 'Invite team member',
    [
      field('Account email', 'email', {
        type: 'email',
        value: member?.email ?? '',
        readOnly: !!member,
      }),
      choose(
        'Role',
        'role',
        [
          ['viewer', 'Viewer'],
          ['finance', 'Finance'],
          ['admin', 'Admin'],
        ],
        member?.role,
      ),
      hint(
        'Viewers can read reports. Finance can also review commissions and record payouts. Admins can manage programs and integrations.',
      ),
      !member &&
        hint(
          'A new link cancels the previous link for this address. Role changes for existing members take effect immediately.',
        ),
    ],
    member ? 'Save role' : 'Create link',
    async (data) => {
      const email = entry(data, 'email');
      const result = await api<{ token: string } | { user_id: string }>('/api/team', 'POST', {
        email,
        role: entry(data, 'role'),
      });
      if ('token' in result) {
        modal(
          'Team invitation',
          hint(
            'Send this link directly to ' + email + '. It works once and expires in seven days.',
          ),
          copyText('Invitation link', location.origin + '/app#team-invite=' + result.token),
        );
      }
      await view.refresh();
    },
  );
}

export async function team(view: View) {
  const [members, invitations] = await Promise.all([
    api<Member[]>('/api/team'),
    api<Invitation[]>('/api/team/invitations'),
  ]);
  return el(
    'div',
    'screen',
    heading(
      'Team',
      button('Invite member', () => invite(view), 'primary'),
    ),
    grid(
      'Members',
      members,
      [
        { title: 'Name', value: (item) => item.name },
        { title: 'Email', value: (item) => item.email },
        { title: 'Role', value: (item) => words(item.role) },
        {
          title: '',
          render: (item) =>
            item.role === 'owner'
              ? ''
              : el(
                  'div',
                  'actions',
                  button('Change role', () => invite(view, item)),
                  button('Remove', () => {
                    edit(
                      'Remove member',
                      [hint(item.name + ' will lose access to this workspace.')],
                      'Remove member',
                      async () => {
                        await api('/api/team/' + item.user_id, 'DELETE');
                        await view.refresh();
                      },
                      { danger: true, done: 'Member removed.' },
                    );
                  }),
                ),
        },
      ],
      blank('No members found.'),
    ),
    invitations.length > 0 &&
      section(
        'Pending invitations',
        grid(
          'Invitations',
          invitations,
          [
            { title: 'Email', value: (item) => item.email },
            { title: 'Role', value: (item) => words(item.role) },
            {
              title: 'Expires',
              value: (item) => item.expires_at,
              render: (item) => stamp(item.expires_at, true),
            },
            {
              title: '',
              render: (item) =>
                button('Revoke', () => {
                  edit(
                    'Revoke invitation',
                    [hint('The link for ' + item.email + ' will stop working.')],
                    'Revoke link',
                    async () => {
                      await api('/api/team/invitations/' + item.id, 'DELETE');
                      await view.refresh();
                    },
                    { danger: true, done: 'Invitation revoked.' },
                  );
                }),
            },
          ],
          blank('No pending invitations.'),
        ),
      ),
  );
}
