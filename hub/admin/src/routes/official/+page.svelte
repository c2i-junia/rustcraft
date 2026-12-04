<!-- Official server: the public lobby and the mini-games it sends players to, in five tabs. Live:
     the lobby, the slots (one world in a container each), the queue, the games now, and cards that
     open the other tabs. Games: every game with its switch, coins and records. Season and events:
     the season, the whim of the week, the announcements. Economy: the coins. Configuration: the
     published version, its draft and history, and the lobby's sleep. A moderator reads Live,
     Games, Season and Configuration without their controls, which the hub refuses them. -->
<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { toast } from '@ui-sdk/svelte/toast';
	import { api, messageOf } from '#lib/api/index.ts';
	import { bytes, realmContainer } from '#lib/api/machine.ts';
	import {
		clock,
		duration,
		minutesSeconds,
		networkApi,
		waitText,
		type AnnouncementItem,
		type ConfigPage,
		type Economy,
		type GameItem,
		type HallRecord,
		type InstanceItem,
		type LobbyCardState,
		type NetworkOverview
	} from '#lib/api/official.ts';
	import { ask } from '#lib/confirm.ts';
	import { plural, when } from '#lib/format.ts';
	import { onTopics } from '#lib/live.svelte.ts';
	import { useCommands } from '#lib/palette.svelte.ts';
	import { isAdmin } from '#lib/session.svelte.ts';
	import { perfApi, TICK_BUDGET_MS, type WorldTick } from '#lib/api/perf.ts';
	import { setQuery } from '#lib/url.ts';
	import { Button, LinkButton, PageHeader, Panel, Pill, Table, Tabs, type TabItem, type Tone } from '#lib/ui/index.ts';
	import AnnouncementsCard from '#lib/components/network/AnnouncementsCard.svelte';
	import ConfigCard from '#lib/components/network/ConfigCard.svelte';
	import EconomyCard from '#lib/components/network/EconomyCard.svelte';
	import GamesTable from '#lib/components/network/GamesTable.svelte';
	import HallCard from '#lib/components/network/HallCard.svelte';
	import LobbyCard from '#lib/components/network/LobbyCard.svelte';
	import SeasonCard from '#lib/components/network/SeasonCard.svelte';

	let overview = $state<NetworkOverview | null>(null);
	let config = $state<ConfigPage | null>(null);
	let instances = $state<InstanceItem[]>([]);
	let memory = $state<Record<string, number>>({});
	let announcements = $state<AnnouncementItem[] | null>(null);
	let economy = $state<Economy | null>(null);
	let records = $state<HallRecord[] | null>(null);
	let error = $state<string | null>(null);
	let now = $state(Date.now() / 1000);

	let latest = 0;
	async function load() {
		const ticket = ++latest;
		try {
			const [nextOverview, nextConfig, network] = await Promise.all([
				networkApi.overview(),
				networkApi.config(),
				networkApi.instances(false)
			]);
			if (ticket !== latest) return;
			overview = nextOverview;
			config = nextConfig;
			instances = network.instances;
			memory = network.memory ?? {};
			now = Date.now() / 1000;
			error = null;
		} catch (failure) {
			if (ticket !== latest) return;
			error = messageOf(failure);
		}
		if (isAdmin()) {
			loadCards();
			perfApi.ticks().then(
				(next) => (ticks = new Map(next.realms.map((tick) => [tick.realm_id, tick]))),
				() => (ticks = new Map())
			);
		}
	}
	/** The tick of each instance whose server sends its telemetry, by realm: admins only. */
	let ticks = $state<Map<string, WorldTick>>(new Map());

	/** What the cards of Live tell of the other tabs, an admin's only: each a plus. */
	async function loadCards() {
		const [told, coins, hall] = await Promise.all([
			networkApi.announcements().catch(() => null),
			networkApi.economy().catch(() => null),
			networkApi.hall().catch(() => null)
		]);
		announcements = told?.announcements ?? null;
		economy = coins;
		records = hall?.records ?? null;
	}

	onMount(load);
	onTopics(['network', 'config', 'realms'], load);

	// The tabs, kept in the address (?tab=games)

	const tabs = $derived<TabItem[]>([
		{ id: 'live', label: 'Live' },
		{ id: 'games', label: 'Games' },
		{ id: 'season', label: 'Season and events' },
		...(isAdmin() ? [{ id: 'economy', label: 'Economy' }] : []),
		{ id: 'config', label: overview ? `Configuration · v${overview.config.version}` : 'Configuration' }
	]);
	const tab = $derived(page.url.searchParams.get('tab') ?? 'live');
	function go(id: string) {
		setQuery({ tab: id === 'live' ? null : id });
	}

	// The lobby

	const lobbyLabel: Record<LobbyCardState, string> = {
		asleep: 'Lobby asleep',
		starting: 'Lobby starting',
		open: 'Lobby open',
		stopping: 'Lobby stopping',
		failed: 'Lobby failed'
	};
	const lobbyTone: Record<LobbyCardState, Tone> = {
		asleep: 'off',
		starting: 'info',
		open: 'ok',
		stopping: 'warn',
		failed: 'danger'
	};
	const awake = $derived(overview?.lobby.state === 'open' || overview?.lobby.state === 'starting');

	function who(actor: string): string {
		return actor.replace(/^(admin|moderator):/, '');
	}

	const lobbyLine = $derived.by(() => {
		const lobby = overview?.lobby;
		if (!lobby) return '';
		const at = lobby.since === null ? null : clock(lobby.since);
		switch (lobby.state) {
			case 'open':
			case 'starting':
				return `since ${at ?? '?'}, ${lobby.woken_by ? `woken by ${who(lobby.woken_by)}` : 'woken by a player'}`;
			case 'asleep':
				if (at === null) return 'no lobby has run yet; the first player wakes it';
				if (lobby.slept_by) return `since ${at}, put to sleep by ${who(lobby.slept_by)}`;
				if (lobby.idle_stopped_after !== null)
					return `since ${at}, after ${duration(lobby.idle_stopped_after)} without a player`;
				return `since ${at}; the next player wakes it`;
			case 'failed':
				return `at ${at ?? '?'}${lobby.failed_reason ? `: ${lobby.failed_reason}` : ''}`;
			default:
				return at ? `since ${at}` : '';
		}
	});

	async function sleepNow() {
		if (!overview) return;
		const players = overview.lobby.players;
		const ok = await ask({
			title: 'Put the lobby to sleep now?',
			description:
				players > 0
					? `Its ${plural(players, 'player')} ${players === 1 ? 'is' : 'are'} disconnected. The next player who comes wakes a lobby again.`
					: 'Nobody is in it. Its server stops now; the next player who comes wakes it again.',
			confirmLabel: 'Put it to sleep',
			destructive: players > 0,
			run: () => networkApi.sleepLobby(players > 0)
		});
		if (ok) {
			toast.success('The lobby is going to sleep.');
			await load();
		}
	}

	async function wake() {
		try {
			const woke = await networkApi.wake();
			if (woke.started) toast.success('The lobby is starting.', { description: 'It opens in a few seconds.' });
			else toast.info('The lobby is already up.');
			await load();
		} catch (failure) {
			toast.error('Not woken', { description: messageOf(failure) });
		}
	}

	async function newAnnouncement() {
		go('season');
		await tick();
		document.getElementById('announcement-text')?.focus();
	}

	// The slots

	const live = new Set(['starting', 'running', 'stopping']);
	const gameNames = $derived(new Map((overview?.games ?? []).map((game) => [game.id, game.name])));

	function instanceName(instance: InstanceItem): string {
		return instance.kind === 'lobby' ? 'Lobby' : (gameNames.get(instance.game ?? '') ?? instance.game ?? 'A game');
	}

	const phaseText: Record<string, string> = {
		waiting: 'Waiting for players',
		playing: 'Playing',
		ending: 'Round over'
	};

	/** The slots held, one card each; the free ones are told in one line, so that a budget of
	 * 13 does not bury the few in use. */
	const slots = $derived(
		instances.filter((instance) => instance.slot !== null && live.has(instance.state))
	);
	const freeSlots = $derived(Math.max(0, (overview?.slots ?? 0) - slots.length));

	function slotLine(instance: InstanceItem): string {
		if (instance.state === 'starting') return 'Starting';
		if (instance.state === 'stopping') return 'Stopping';
		const phase = instance.kind === 'game' && instance.phase ? phaseText[instance.phase] : 'Open';
		return `${phase} · ${plural(instance.players, 'player')}`;
	}

	async function stop(instance: InstanceItem) {
		const name = instanceName(instance);
		const ok = await ask({
			title: `Stop ${name}?`,
			description: `It shuts down${instance.players > 0 ? `, and its ${plural(instance.players, 'player')} are disconnected` : ''}. Nothing of it is saved. The hub starts another one when players need it.`,
			confirmLabel: 'Stop it',
			destructive: true,
			run: () => api.stopRealm(instance.id)
		});
		if (ok) {
			toast.success(`${name} is stopping.`, { description: 'It stops in the background.' });
			await load();
		}
	}

	// The queue and the games now

	const queueLine = $derived.by(() => {
		const queue = overview?.queue;
		if (!queue) return '';
		const waiting = queue.waiting.map((item) => {
			const wait = item.since === null ? '' : `, for ${waitText(Math.max(0, now - item.since))}`;
			return `${plural(item.players, 'player')} ${item.players === 1 ? 'waits' : 'wait'} for ${item.name} (needs ${item.min_players})${wait}`;
		});
		const head = waiting.length > 0 ? `Queue: ${waiting.join('; ')}.` : 'Queue: nobody waits for a round.';
		const longest = queue.longest_today
			? ` Longest wait today: ${waitText(queue.longest_today.secs)}, for ${gameNames.get(queue.longest_today.game) ?? queue.longest_today.game}.`
			: '';
		return head + longest;
	});

	function gameNow(game: GameItem): string {
		if (!game.enabled) return 'off';
		const mine = instances.filter((instance) => instance.game === game.id && live.has(instance.state));
		const playing = mine
			.filter((instance) => instance.phase === 'playing' || instance.phase === 'ending')
			.reduce((sum, instance) => sum + instance.players, 0);
		const waiting = (overview?.queue.waiting ?? [])
			.filter((item) => item.game === game.id)
			.reduce((sum, item) => sum + item.players, 0);
		const parts = [];
		if (playing > 0) parts.push(`${playing} playing`);
		if (waiting > 0) parts.push(`${waiting} waiting`);
		if (parts.length === 0 && mine.length > 0) parts.push('starting');
		return parts.length > 0 ? parts.join(', ') : 'idle';
	}

	const mostRounds = $derived(Math.max(1, ...(overview?.games ?? []).map((game) => game.rounds_week)));
	const liveGames = $derived(
		[...(overview?.games ?? [])].sort(
			(a, b) => Number(b.enabled) - Number(a.enabled) || b.rounds_week - a.rounds_week
		)
	);

	// The cards of Live

	interface Card {
		id: string;
		title: string;
		main: string;
		detail: string;
		action: string;
		tab: string;
	}

	const cards = $derived.by(() => {
		if (!overview) return [];
		const season = overview.season;
		const whim = overview.whim;
		const list: Card[] = [
			{
				id: 'season',
				title: 'Season',
				main:
					season.number === null || season.phase === null
						? 'No season is planned'
						: season.phase === 'running'
							? `Season ${season.number}, week ${season.week} of ${season.weeks}`
							: season.phase === 'upcoming'
								? `Season ${season.number} begins in ${plural(season.days, 'day')}`
								: 'No season is running',
				detail:
					season.phase === 'running'
						? `${plural(season.days, 'day')} left. The featured game of the week shows on the season board.`
						: 'Featured games and the season board are hidden until the next one.',
				action: season.phase === 'running' ? 'See the season' : 'Plan a season',
				tab: 'season'
			},
			{
				id: 'whim',
				title: 'Whim of the week',
				main: whim.current?.name ?? 'No whim this week',
				detail: `${whim.current ? `${whim.current.text}. ` : ''}${whim.forced ? 'Forced by an admin. ' : ''}Applies to worlds that start from now on.`,
				action: 'Change it',
				tab: 'season'
			}
		];
		if (announcements) {
			const running = announcements.filter((item) => item.state === 'running');
			const next = announcements
				.filter((item) => item.state === 'scheduled')
				.sort((a, b) => a.starts_at - b.starts_at)[0];
			list.push({
				id: 'announce',
				title: 'Announcements',
				main:
					running.length > 0
						? `“${running[0].text}”${running.length > 1 ? ` and ${running.length - 1} more` : ''}`
						: 'Nothing is shown in the game',
				detail: next
					? `Next: “${next.text}”, from ${when(next.starts_at)}.`
					: 'None is scheduled.',
				action: 'See the schedule',
				tab: 'season'
			});
		}
		if (economy) {
			const today = economy.days.at(-1)?.coins ?? 0;
			list.push({
				id: 'economy',
				title: 'Economy',
				main: `${number.format(today)} coins earned today`,
				detail: `${number.format(economy.circulation)} in circulation among ${plural(economy.holders, 'player')}.${economy.top[0] ? ` Most bought: ${economy.top[0].cosmetic}.` : ''}`,
				action: 'Open the economy',
				tab: 'economy'
			});
		}
		if (records) {
			list.push({
				id: 'hall',
				title: 'Hall of Records',
				main: records.length > 0 ? plural(records.length, 'record') : 'No record yet',
				detail: 'A record that looks wrong can be removed, with its ghosts.',
				action: 'See all records',
				tab: 'games'
			});
		}
		return list;
	});

	const number = new Intl.NumberFormat();

	useCommands('network', () => [
		...(isAdmin() && awake
			? [
					{
						id: 'network:sleep',
						label: 'Put the lobby to sleep',
						group: 'Official server',
						keywords: ['stop', 'lobby', 'official'],
						run: sleepNow
					}
				]
			: []),
		...instances
			.filter((instance) => isAdmin() && live.has(instance.state))
			.map((instance) => ({
				id: `network:stop:${instance.id}`,
				label: `Stop ${instanceName(instance)}`,
				group: 'Official server',
				hint: plural(instance.players, 'player'),
				keywords: ['instance', 'shut down'],
				run: () => stop(instance)
			}))
	]);
</script>

<svelte:head>
	<title>Official server · Rustcraft hub admin</title>
</svelte:head>

<div class="page">
	<PageHeader
		title="Official server"
		mode="official"
		subtitle="The public server: one lobby and the mini-games it sends players to."
	>
		{#snippet actions()}
			{#if isAdmin() && overview}
				{#if awake}
					<Button onclick={sleepNow}>Put the lobby to sleep</Button>
				{:else}
					<Button onclick={wake}>Wake the lobby</Button>
				{/if}
				<Button variant="primary" onclick={newAnnouncement}>New announcement</Button>
			{/if}
		{/snippet}
	</PageHeader>

	{#if error}
		<p class="form-error" role="alert">{error}</p>
	{/if}

	{#if overview && config}
		<Tabs label="Official server" {tabs} value={tab} onchange={go}>
			{#snippet children(id)}
				{#if id === 'live' && overview}
					<div class="tab">
						<section class="state" aria-label="State">
							<div class="state-lobby">
								<Pill tone={lobbyTone[overview.lobby.state]} size="lg" dot>{lobbyLabel[overview.lobby.state]}</Pill>
								<span class="muted">{lobbyLine}</span>
							</div>
							<div class="figure">
								<span class="big">{overview.players}</span>
								<span class="muted">players · peak today {overview.peak_today}</span>
							</div>
							<div class="figure">
								<span class="big">{overview.slots_used}/{overview.slots}</span>
								<span class="muted">slots used</span>
							</div>
							<div class="sleeps muted">
								Sleeps {duration(overview.sleep.idle_seconds)} after the last player leaves.
								<Button size="sm" onclick={() => go('config')}>Change</Button>
							</div>
						</section>

						<div class="columns">
							<div class="main">
								<Panel title="Slots" note="One slot = one world running in a container">
									{#snippet footer()}
										<span aria-live="polite">{queueLine}</span>
									{/snippet}
									<div class="slots">
										{#each slots as instance, index (instance.id)}
												<div class="slot used">
													<div class="slot-head">
														<span>Slot {(instance.slot ?? index) + 1}</span>
														{#if memory[instance.id] !== undefined}<span>{bytes(memory[instance.id])}</span>{/if}
													</div>
													<div class="slot-name">{instanceName(instance)}</div>
													{#if ticks.get(instance.id)}
														{@const tick = ticks.get(instance.id)!}
														<a
															class="tick"
															href={resolve('/performance/servers/[id]', { id: tick.server_id })}
															title="The 95th percentile of its ticks over its last minutes; a tick has 50 ms"
															><Pill tone={tick.tick_p95 < TICK_BUDGET_MS ? 'ok' : 'warn'}
																>tick p95 {Math.round(tick.tick_p95)} ms</Pill
															></a
														>
													{/if}
													<div class="slot-line">{slotLine(instance)}</div>
													<div class="slot-line faint">
														{instance.state === 'running' ? 'Open' : 'Since'} for {duration(
															Math.max(0, Math.round(now - instance.state_changed_at))
														)}
													</div>
													{#if isAdmin()}
														<div class="slot-actions">
															<LinkButton size="sm" href="{resolve('/machine')}?logs={realmContainer(instance.id)}#logs"
																>Logs</LinkButton
															>
															<Button size="sm" variant="danger" onclick={() => stop(instance)}>Stop</Button>
														</div>
													{/if}
												</div>
										{/each}
										{#if freeSlots > 0 && slots.length > 0}
											<div class="slot free">
												<div class="slot-name">{freeSlots} free</div>
												<div class="slot-line">
													Each takes a lobby or a game when players need one.
												</div>
											</div>
										{/if}
									</div>
									{#if slots.length === 0}
										<p class="muted">
											{plural(freeSlots, 'free slot')}: each takes a lobby or a game when players need one.
										</p>
									{/if}
								</Panel>

								<Panel title="Games" flush>
									{#snippet aside()}
										<Button size="sm" onclick={() => go('games')}>All {overview?.games.length} games</Button>
									{/snippet}
									{#snippet footer()}
										Turning a game off (Games tab) closes its portal in the lobby at once. Rounds already running
										finish. The average wait runs from a player's place in a game to the start of its round.
									{/snippet}
									<Table label="Games now" minWidth={640}>
										<thead>
											<tr>
												<th scope="col">Game</th>
												<th scope="col">On</th>
												<th scope="col">Players</th>
												<th scope="col">Rounds, 7 days</th>
												<th scope="col">Now</th>
												<th scope="col" class="num">Avg wait</th>
											</tr>
										</thead>
										<tbody>
											{#each liveGames as game (game.id)}
												<tr class:off={!game.enabled}>
													<th scope="row">{game.name}</th>
													<td><Pill tone={game.enabled ? 'ok' : 'off'}>{game.enabled ? 'On' : 'Off'}</Pill></td>
													<td>{game.min_players === game.max_players ? game.min_players : `${game.min_players} to ${game.max_players}`}</td>
													<td>
														<span class="rounds">
															<span
																class="rounds-bar"
																aria-hidden="true"
																style:width="{Math.max(4, Math.round((game.rounds_week / mostRounds) * 80))}px"
															></span>
															{game.rounds_week}
														</span>
													</td>
													<td>{gameNow(game)}</td>
													<td class="num" title={game.waits_week > 0 ? `${plural(game.waits_week, 'wait')} over 7 days` : undefined}
														>{game.avg_wait_secs === null ? 'n/a' : minutesSeconds(game.avg_wait_secs)}</td
													>
												</tr>
											{/each}
										</tbody>
									</Table>
								</Panel>
							</div>

							<div class="side">
								{#each cards as card (card.id)}
									<Panel title={card.title} level={2}>
										<div class="card-main">{card.main}</div>
										<p class="card-detail">{card.detail}</p>
										<div><Button size="sm" onclick={() => go(card.tab)}>{card.action}</Button></div>
									</Panel>
								{/each}
							</div>
						</div>
					</div>
				{:else if id === 'games'}
					<div class="tab" class:readonly={!isAdmin()} inert={!isAdmin()}>
						<GamesTable overview={overview!} config={config!} reload={load} />
						{#if isAdmin()}<HallCard games={overview!.games} />{/if}
					</div>
				{:else if id === 'season'}
					<div class="tab" class:readonly={!isAdmin()} inert={!isAdmin()}>
						<SeasonCard overview={overview!} config={config!} reload={load} />
						{#if isAdmin()}<AnnouncementsCard />{/if}
					</div>
				{:else if id === 'economy' && isAdmin()}
					<div class="tab"><EconomyCard /></div>
				{:else if id === 'config'}
					<div class="tab" class:readonly={!isAdmin()} inert={!isAdmin()}>
						<ConfigCard config={config!} reload={load} />
						<LobbyCard overview={overview!} reload={load} />
					</div>
				{/if}
			{/snippet}
		</Tabs>
	{:else if !error}
		<p class="muted">Loading…</p>
	{/if}

	{#if !isAdmin()}
		<p class="muted small">
			Reports and mutes are on the <a href={resolve('/moderation')}>Moderation</a> page.
		</p>
	{/if}
</div>

<style>
	.tab {
		display: flex;
		flex-direction: column;
		gap: 16px;
		padding-top: 16px;
	}
	.state {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 14px 28px;
		padding: 16px 18px;
		border: 2px solid var(--line);
		background: var(--mode-official-bg);
	}
	.state-lobby {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
	}
	.figure {
		display: flex;
		align-items: baseline;
		gap: 8px;
	}
	.big {
		font-family: var(--display);
		font-size: 28px;
		font-weight: 700;
		line-height: 1;
		color: var(--fg-strong);
	}
	.sleeps {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-left: auto;
	}
	.columns {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.main {
		flex: 3 1 560px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.side {
		flex: 1 1 280px;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.slots {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
		gap: 10px;
	}
	.slot {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 12px;
		min-height: 128px;
	}
	.slot.used {
		background: var(--mode-official-bg);
		border: 2px solid var(--mode-official);
	}
	.slot.free {
		border: 2px dashed var(--line-strong);
		color: var(--muted);
	}
	.slot-head {
		display: flex;
		justify-content: space-between;
		font-size: 11px;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--muted);
	}
	.slot-name {
		font-family: var(--display);
		font-weight: 600;
		font-size: 16px;
		color: var(--fg-strong);
	}
	.slot.free .slot-name {
		color: var(--fg-2);
	}
	.tick {
		align-self: flex-start;
	}
	.tick:hover {
		text-decoration: none;
	}
	.slot-line {
		font-size: 13px;
	}
	.slot-actions {
		display: flex;
		gap: 6px;
		margin-top: auto;
		padding-top: 6px;
	}
	.rounds {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.rounds-bar {
		display: inline-block;
		height: 8px;
		background: var(--mode-official);
	}
	tr.off th {
		color: var(--muted);
	}
	.card-main {
		font-weight: 600;
		color: var(--fg-strong);
	}
	.card-detail {
		margin: 4px 0 10px;
		font-size: 13px;
		color: var(--fg-2);
	}
	.small {
		font-size: 13px;
		margin: 0;
	}
	.readonly :global(button),
	.readonly :global(form) {
		display: none;
	}
</style>
