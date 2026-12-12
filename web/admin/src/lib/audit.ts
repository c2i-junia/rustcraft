// How the admin tells a row of the audit log: its area, who did it, and what, in words.

import type { Area, AuditItem } from './api/log.ts';

export const AREAS: { id: Area; label: string; color: string }[] = [
	{ id: 'official', label: 'Official server', color: 'var(--mode-official)' },
	{ id: 'realms', label: 'Realms', color: 'var(--mode-realms)' },
	{ id: 'invites', label: 'Friend invites', color: 'var(--mode-invites)' },
	{ id: 'players', label: 'Players', color: 'var(--mode-plain)' },
	{ id: 'moderation', label: 'Moderation', color: 'var(--mode-plain)' },
	{ id: 'staff', label: 'Staff', color: 'var(--mode-plain)' },
	{ id: 'machine', label: 'Machine', color: 'var(--mode-hub)' },
	{ id: 'performance', label: 'Performance', color: 'var(--mode-perf)' }
];

export function areaOf(id: Area | null | undefined) {
	return AREAS.find((area) => area.id === id) ?? null;
}

/** Who did it, readable: `tob`, `noe` (a moderator), `admin-cli`, the player themselves. */
export function actorName(entry: Pick<AuditItem, 'actor' | 'username'>): {
	name: string;
	role: string | null;
} {
	const actor = entry.actor;
	if (actor.startsWith('admin:')) return { name: actor.slice(6), role: null };
	if (actor.startsWith('moderator:')) return { name: actor.slice(10), role: 'moderator' };
	if (actor === 'self') return { name: entry.username ?? 'a player', role: 'themselves' };
	if (actor === 'anonymous') return { name: 'someone', role: 'not logged in' };
	return { name: actor, role: null };
}

/** The actor as filters list it. */
export function actorLabel(actor: string): string {
	const { name, role } = actorName({ actor, username: null });
	if (actor === 'self') return 'Players themselves';
	return role ? `${name} (${role})` : name;
}

const text = (value: unknown) => (typeof value === 'string' || typeof value === 'number' ? String(value) : '');

/** What a row did, in words: `{X}` stands for the account it is about. */
const WHAT: Record<string, (details: Record<string, unknown>) => string> = {
	signup: (d) => (d.from === 'site' ? 'signed up on the site' : 'signed up'),
	login: () => 'logged in to the game',
	account_web_login: () => 'logged in to the site',
	login_failed: () => 'failed to log in as {X}',
	password_changed: () => 'changed their password',
	recovery_used: () => 'used their recovery code',
	certificate_issued: () => 'got a game certificate',
	account_deleted: () => 'deleted the account {X}',
	password_reset: () => 'reset the password of {X}',
	sessions_ended: () => 'ended the sessions of {X}',
	admin_login: () => 'logged in to the admin',
	admin_login_refused: () => 'was refused at the admin',
	admin_logout: () => 'logged out of the admin',
	admin_session_ended: () => 'ended the admin session of {X}',
	role_granted: (d) => `gave {X} the role ${text(d.role)}`,
	role_revoked: (d) => `took the role ${text(d.role)} from {X}`,
	realm_quota_set: (d) => `set the realms of {X} to ${text(d.realm_quota)}`,
	suspended: () => 'suspended {X}',
	unsuspended: () => 'lifted the suspension of {X}',
	network_warned: () => 'warned {X}',
	network_warning_withdrawn: () => 'withdrew a warning of {X}',
	network_muted: () => 'muted {X}',
	network_unmuted: () => 'unmuted {X}',
	network_report_resolved: () => 'resolved a report about {X}',
	network_reports_resolved: () => 'resolved the reports about {X}',
	network_config_draft_saved: () => 'saved a draft of the official server’s configuration',
	network_config_draft_discarded: () => 'discarded the draft of the configuration',
	network_config_published: (d) =>
		`published the configuration${d.version !== undefined ? `, version ${text(d.version)}` : ''}`,
	network_lobby_woken: () => 'woke the lobby',
	network_lobby_slept: () => 'put the lobby to sleep',
	network_sleep_set: () => 'changed when the official server sleeps',
	habitants_set: (d) => (d.enabled === false ? 'turned the habitants off' : `set the habitants on, ${text(d.population_factor)}×`),
	network_announcement_created: (d) => (d.text ? `announced “${text(d.text)}”` : 'made an announcement'),
	network_announcement_stopped: () => 'stopped an announcement',
	network_record_removed: (d) => `removed a record of {X}${d.game ? ` in ${text(d.game)}` : ''}`,
	realm_started: (d) => `started the realm ${text(d.name) || 'of {X}'}`,
	realm_stopped: (d) => `stopped the realm ${text(d.name) || 'of {X}'}`,
	realm_archived: (d) => `archived the realm ${text(d.name) || 'of {X}'}`,
	relay_limits_set: () => 'changed the limits of the relay',
	relay_paused: () => 'paused friend invites',
	relay_resumed: () => 'resumed friend invites',
	invite_ended: (d) =>
		`ended the invitation of {X}${typeof d.friends === 'number' ? `, ${d.friends} friend${d.friends === 1 ? '' : 's'} disconnected` : ''}`,
	hub_update_requested: () => 'asked to deploy main',
	hub_rollback_requested: (d) => `asked to roll back${d.to ? ` to ${text(d.to).slice(0, 7)}` : ''}`,
	telemetry_token_created: (d) =>
		d.name ? `created the telemetry token “${text(d.name)}”` : 'created a telemetry token',
	telemetry_token_revoked: (d) =>
		d.name ? `revoked the telemetry token “${text(d.name)}”` : 'revoked a telemetry token'
};

/** What a row did, split around the account it is about (`account` is true for that part). */
export function whatOf(entry: AuditItem): { text: string; account: boolean }[] {
	const sentence = WHAT[entry.action]?.(entry.details) ?? entry.action.replaceAll('_', ' ');
	const name = entry.username ?? 'an account';
	const parts = sentence.split('{X}');
	return parts.flatMap((part, index) =>
		index === 0 ? [{ text: part, account: false }] : [{ text: name, account: true }, { text: part, account: false }]
	).filter((part) => part.text.length > 0);
}

/** The details a sentence already tells, which the Details column leaves out. */
export const TOLD = new Set(['role', 'realm_quota', 'text', 'name', 'version', 'friends']);
