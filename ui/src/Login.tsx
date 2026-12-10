import { type FormEvent, useState } from 'react';
import { ApiError, request, session } from './api';
import { t } from './i18n';
import LocaleSwitcher from './LocaleSwitcher';

export default function Login({ notice, onLogin }: { notice: string; onLogin: () => void }) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState(notice);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError('');
    request<{ token: string }>('/api/auth/login', 'POST', { email, password })
      .then(({ token }) => {
        session.set(token);
        onLogin();
      })
      .catch((e) =>
        setError(e instanceof ApiError && e.status === 401 ? t('login.failed') : e.message),
      );
  };

  return (
    <main className="flex min-h-screen items-center justify-center px-4">
      <form onSubmit={submit} noValidate className="card w-full max-w-sm space-y-4 p-6">
        <h1 className="text-xl font-semibold">{t('login.title')}</h1>
        <label className="block text-sm font-medium">
          {t('login.email')}
          <input className="input mt-1" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        </label>
        <label className="block text-sm font-medium">
          {t('login.password')}
          <input className="input mt-1" type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
        </label>
        {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
        <button type="submit" className="btn-primary w-full justify-center">{t('actions.sign_in')}</button>
        <LocaleSwitcher />
      </form>
    </main>
  );
}
