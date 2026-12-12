// The account pages of the hub (`hub/src/account_web.rs`), called from this site with the
// hub's cookie: `credentials: 'include'`, and the header the hub asks of every change.

export const HUB = 'https://hub.rustcraft.dev';
const HEADER = { 'X-Rustcraft-Account': '1' };

export interface CloudWorld {
	id: string;
	name: string;
	size: number;
	revision: number;
	game_version?: string | null;
	device?: string | null;
	uploaded_at: number;
	backup?: { size: number; revision: number; uploaded_at: number } | null;
}

export interface CloudList {
	worlds: CloudWorld[];
	can_upload: boolean;
	limits: {
		max_world_bytes: number;
		max_worlds: number;
		max_total_bytes: number;
		used_bytes: number;
	};
}

export interface AccountPage {
	id: string;
	username: string;
	created_at: number;
	roles: string[];
	staff: boolean;
	admin_url: string | null;
	skin: string | null;
	coins: number;
	played: number;
	wins: number;
	friends: string[];
	cloud: CloudList;
}

/** What the hub said, as an error: its message, or why it could not be asked. */
export class HubError extends Error {
	constructor(
		message: string,
		readonly status: number
	) {
		super(message);
	}
}

async function call(method: string, path: string, body?: unknown): Promise<Response> {
	let response: Response;
	try {
		response = await fetch(`${HUB}${path}`, {
			method,
			credentials: 'include',
			headers: body === undefined ? HEADER : { ...HEADER, 'Content-Type': 'application/json' },
			body: body === undefined ? undefined : JSON.stringify(body)
		});
	} catch {
		throw new HubError('the account service cannot be reached', 0);
	}
	if (!response.ok) {
		let message = `the account service answered ${response.status}`;
		try {
			const error = await response.json();
			if (typeof error.message === 'string') message = error.message;
		} catch {
			// a proxy's page
		}
		throw new HubError(message, response.status);
	}
	return response;
}

/** The account of the cookie, or `null` when logged out. */
export async function fetchAccount(): Promise<AccountPage | null> {
	try {
		return await (await call('GET', '/v1/account/me')).json();
	} catch (error) {
		if (error instanceof HubError && error.status === 401) return null;
		throw error;
	}
}

export async function logIn(username: string, password: string): Promise<void> {
	await call('POST', '/v1/account/session', { username, password });
}

/**
 * Makes an account, by the rules and limits of the game's sign-up, and logs it in. Returns the
 * recovery code, shown once.
 */
export async function signUp(username: string, password: string): Promise<string> {
	const created = await (await call('POST', '/v1/account/signup', { username, password })).json();
	return created.recovery_code;
}

/** Ends the session on the hub and clears its cookie. */
export async function logOut(): Promise<void> {
	await call('DELETE', '/v1/account/session');
}

export async function deleteWorld(id: string): Promise<void> {
	await call('DELETE', `/v1/account/worlds/${encodeURIComponent(id)}`);
}

/** Saves the archive of a world as a file of the browser's downloads. */
export async function downloadWorld(world: CloudWorld): Promise<void> {
	const response = await call('GET', `/v1/account/worlds/${encodeURIComponent(world.id)}/archive`);
	const url = URL.createObjectURL(await response.blob());
	const link = document.createElement('a');
	link.href = url;
	link.download = `${world.name}.rcw`;
	link.click();
	setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** A size as a file manager says it. */
export function formatSize(bytes: number): string {
	if (bytes < 1024 * 1024) return `${Math.max(1, Math.ceil(bytes / 1024))} kb`;
	if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} mb`;
	return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} gb`;
}

/** A date of Unix seconds, as the reader's locale writes it. */
export function formatDate(seconds: number): string {
	return new Date(seconds * 1000).toLocaleString(undefined, {
		dateStyle: 'medium',
		timeStyle: 'short'
	});
}
