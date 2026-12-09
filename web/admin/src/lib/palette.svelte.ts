// The command palette (Ctrl K / Cmd K): a registry of commands. The layout adds the navigation;
// each page adds its own with `useCommands` while it is shown, and the palette searches the
// accounts as the admin types. A command that changes something calls the page's own function,
// so that a risky one opens the page's confirmation instead of running at once.

export interface PaletteCommand {
	/** Unique among all the commands. */
	id: string;
	label: string;
	/** The heading it shows under: "Go to", or the page's name. */
	group: string;
	/** More words the search matches. */
	keywords?: string[];
	/** A short text after the label, such as a state. */
	hint?: string;
	run: () => unknown;
}

class Palette {
	open = $state(false);
	#sources = $state<Record<string, () => PaletteCommand[]>>({});

	/** Adds the commands of `source` (read each time the palette shows them); the returned
	 * function takes them away. A source registered again replaces the one before. */
	register(source: string, commands: () => PaletteCommand[]): () => void {
		this.#sources[source] = commands;
		return () => {
			if (this.#sources[source] === commands) delete this.#sources[source];
		};
	}

	/** Every command, in the order of their sources, the navigation first. */
	commands(): PaletteCommand[] {
		return Object.values(this.#sources).flatMap((commands) => commands());
	}

	/** Runs `command` once the palette has closed, so that a dialog it opens takes the focus. */
	run(command: PaletteCommand) {
		this.open = false;
		queueMicrotask(() => command.run());
	}
}

export const palette = new Palette();

/** In a component: adds its commands to the palette while it lives. `commands` is read when the
 * palette shows them, so it may use the page's state. */
export function useCommands(source: string, commands: () => PaletteCommand[]) {
	$effect(() => palette.register(source, commands));
}
