import { api } from '../lib/api';
import { button, copyText, edit, field, hint, modal, notify } from './ui';

export function createRecoveryCode() {
  return button('Create recovery code', () => {
    edit(
      'Create recovery code',
      [
        hint('Save the code in a password manager. A new code replaces the previous one.'),
        field('Current password', 'current', {
          type: 'password',
          autocomplete: 'current-password',
        }),
      ],
      'Create code',
      async (data) => {
        const result = await api<{ code: string }>('/api/recovery', 'POST', {
          current: data.get('current'),
        });
        modal(
          'Save your recovery code',
          hint('Use this code once if you lose your password. A password change cancels it.'),
          copyText('Recovery code', result.code),
        );
      },
    );
  });
}

export function recover() {
  edit(
    'Reset password',
    [
      hint(
        'Use the code you saved in Account. A reset signs you out on all devices and revokes your API keys.',
      ),
      field('Email address', 'email', { type: 'email', autocomplete: 'email' }),
      field('Recovery code', 'code', { type: 'password', autocomplete: 'off' }),
      field(
        'New password',
        'password',
        { type: 'password', autocomplete: 'new-password', minLength: 12 },
        'Use at least 12 characters.',
      ),
    ],
    'Reset password',
    async (data) => {
      await api('/api/recovery/reset', 'POST', Object.fromEntries(data));
      notify('Password reset. Sign in with the new password.');
    },
  );
}
