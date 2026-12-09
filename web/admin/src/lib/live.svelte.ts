// The hub's live stream, GET /v1/admin/stream: Server-Sent Events that only say what changed.
// A page names the topics it shows with `onTopics`, and reads its data again when one comes.
// After a gap (the hub restarted, the network dropped), every listener reads again, since
// events may have been missed.

export type Topic =
	| 'pulse'
	| 'network'
	| 'realms'
	| 'reports'
	| 'accounts'
	| 'update'
	| 'config'
	| 'invites'
	| 'habitants';

export const TOPICS: readonly Topic[] = [
	'pulse',
	'network',
	'realms',
	'reports',
	'accounts',
	'update',
	'config',
	'invites',
	'habitants'
];

const STREAM = '/v1/admin/stream';
/** How long a closed stream waits before it opens again (a 401 closes it for good). */
const RETRY_MS = 5_000;
/** Bursts of one topic (a world starting, then running) make one reload. */
const SETTLE_MS = 250;

interface Listener {
	topics: ReadonlySet<Topic>;
	run: () => void;
}

class Live {
	/** Whether the stream is open now. */
	connected = $state(false);
	#source: EventSource | null = null;
	#retry: ReturnType<typeof setTimeout> | null = null;
	#listeners = new Set<Listener>();
	/** Whether the stream was lost since it last opened, so that the next open reloads all. */
	#gap = false;

	start() {
		if (this.#source || typeof EventSource === 'undefined') return;
		const source = new EventSource(STREAM);
		this.#source = source;
		for (const topic of TOPICS) source.addEventListener(topic, () => this.#emit([topic]));
		source.onopen = () => {
			this.connected = true;
			if (this.#gap) {
				this.#gap = false;
				this.#emit(TOPICS);
			}
		};
		source.onerror = () => {
			this.connected = false;
			this.#gap = true;
			// CONNECTING: the browser retries by itself. CLOSED: it gave up (a 401, a 5xx).
			if (source.readyState === EventSource.CLOSED) {
				this.#close();
				this.#retry = setTimeout(() => {
					this.#retry = null;
					this.start();
				}, RETRY_MS);
			}
		};
	}

	stop() {
		if (this.#retry) clearTimeout(this.#retry);
		this.#retry = null;
		this.#close();
		this.#gap = false;
	}

	#close() {
		this.#source?.close();
		this.#source = null;
		this.connected = false;
	}

	/** Runs `run` when one of `topics` comes; the returned function stops it. */
	on(topics: readonly Topic[], run: () => void): () => void {
		const listener: Listener = { topics: new Set(topics), run };
		this.#listeners.add(listener);
		return () => this.#listeners.delete(listener);
	}

	#emit(topics: readonly Topic[]) {
		for (const listener of this.#listeners) {
			if (topics.some((topic) => listener.topics.has(topic))) listener.run();
		}
	}
}

export const live = new Live();

/** In a component: runs `reload` when one of `topics` changes, while the component lives. A
 * burst of events makes one reload. */
export function onTopics(topics: readonly Topic[], reload: () => unknown) {
	$effect(() => {
		let timer: ReturnType<typeof setTimeout> | null = null;
		const off = live.on(topics, () => {
			if (timer) clearTimeout(timer);
			timer = setTimeout(() => {
				timer = null;
				reload();
			}, SETTLE_MS);
		});
		return () => {
			off();
			if (timer) clearTimeout(timer);
		};
	});
}
