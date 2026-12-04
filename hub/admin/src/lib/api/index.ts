// The admin API, gathered: `api.<call>` for the common zones, and every type of them.
//
// A zone with helpers of its own (`official.ts`, `machine.ts`) is imported directly from its
// module, as is any new one: a page's lot adds `src/lib/api/<zone>.ts` with its types and a
// `<zone>Api` object, and imports it from there, without touching this file.

import { logApi } from './log.ts';
import { moderationApi } from './moderation.ts';
import { playersApi } from './players.ts';
import { pulseApi } from './pulse.ts';
import { realmsApi } from './realms.ts';
import { sessionApi } from './session.ts';

export * from './client.ts';
export * from './log.ts';
export * from './moderation.ts';
export * from './players.ts';
export * from './pulse.ts';
export * from './realms.ts';
export * from './session.ts';

export const api = {
	...sessionApi,
	...pulseApi,
	...playersApi,
	...realmsApi,
	...moderationApi,
	...logApi
};
