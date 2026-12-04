import type { Me } from './api/session.ts';

/** Who is logged in, once GET /me has answered. */
export const session = $state<{ me: Me | null }>({ me: null });

/** Whether an admin is logged in: a moderator is shown fewer pages and actions. */
export function isAdmin(): boolean {
	return session.me?.role === 'admin';
}
