import { createElement, type ReactNode } from 'react';
import { PanelItemType } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { setComposerDraft } from '@/pages/ChatPage/ChatInput/composerEvents';
import type { NativeCommand } from '@/shared';
import { CommandPaletteCommand, SlashCommand } from '../../types';
import { ArgumentHintSuffix } from './ArgumentHintSuffix';

/** Where the argument goes in a body. */
const ARGUMENTS = '$ARGUMENTS';

/**
 * One of the user's own commands. A body with `$ARGUMENTS` first completes the composer to
 * `/<name> `, so the argument is the user's to type: pressing Enter on a partial name (`/hel`), or
 * on the full name with no space (`/hello`), must never send a half-written command. Once the name
 * is followed by whitespace, Enter sends — an empty argument after `/hello ` is deliberate — and
 * the body becomes the message text with the placeholder replaced. A body without the placeholder
 * runs at once. The transcript shows the expanded text, not `/<name>`.
 */
export class CustomCommand extends SlashCommand {
  readonly id: string;
  readonly label: string;
  readonly order: number;
  /** A skill's `argument-hint`, shown muted after the name; absent when it has none. */
  readonly labelSuffix?: () => ReactNode;

  constructor(
    private readonly command: NativeCommand,
    order: number,
  ) {
    super();
    this.id = `custom-command-${command.name}`;
    this.label = `/${command.name}`;
    this.order = order;
    const hint = command.argumentHint?.trim();
    if (hint) this.labelSuffix = () => createElement(ArgumentHintSuffix, { hint });
  }

  get description(): string {
    return this.command.description;
  }

  async execute(): Promise<void> {
    const services = this.getServices();
    const input = services.chatStream.input;
    // Only text after the whole name counts: `/reviewer` is not `/review` plus arguments.
    const rest = input.startsWith(this.label) ? input.slice(this.label.length) : '';
    const argued = /^\s/.test(rest);
    if (this.command.body.includes(ARGUMENTS) && !argued) {
      // Complete and return: the composer places the caret after the space and reopens the panel,
      // so the next Enter sends through this same expansion.
      setComposerDraft(`${this.label} `);
      return;
    }
    const text = this.command.body.split(ARGUMENTS).join(rest.trim()).trim();
    if (!text) return;
    services.chatStream.sendMessage(text, services.session.inputMode);
  }
}

/**
 * A command file that cannot run: listed with the reason instead of running
 * something broken or oversized.
 */
export class BrokenCommandItem implements CommandPaletteCommand {
  readonly type = PanelItemType.Command;
  readonly disabled = true;

  constructor(
    readonly id: string,
    readonly label: string,
    readonly description: string,
    readonly order: number,
  ) {}

  async execute(): Promise<void> {
    // Listed so the user can see why it does not work; it never runs.
  }
}

/** Built on demand, so the reason text resolves in the current language. */
export function getCustomCommandItems(commands: NativeCommand[]): CommandPaletteCommand[] {
  return commands.map((command, index) => {
    if (command.problem) {
      return new BrokenCommandItem(
        `custom-command-${command.name}`,
        `/${command.name}`,
        i18n.t(`commandPalette:customCommands.problem.${command.problem}`),
        index,
      );
    }
    return new CustomCommand(command, index);
  });
}
