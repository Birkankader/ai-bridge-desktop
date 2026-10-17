import { Context, ContextType } from '../../../../types';

/** An image sent as text to a model that cannot see images (backend image-summary.ts). */
export interface ImageSummary {
  /** The attached file's name. */
  file: string;
  /** The whole <image-summary> block, as the model received it. */
  text: string;
}

/**
 * Parses system tags out of a user message to extract context, and returns the cleaned-up text
 *
 * Tags that are extracted:
 * - <ide_opened_file>...</ide_opened_file> → Context { type: 'file' }
 * - <ide_selection>...</ide_selection> → Context { type: 'selection' }
 * - <command-name>...</command-name> → extracted into the commandName field
 *
 * Tags that are only removed:
 * - <system-reminder>...</system-reminder>
 * - <task-notification>...</task-notification> → background workflow completion signal. If a Workflow
 *   card matches its tool-use-id, mergeToolResults has already attached it to that card and hidden this
 *   entry, so it never gets here. What does get here is the unmatched case (e.g. a background
 *   Agent/Task notification — its tool-use-id doesn't match a main-thread tool_use, issue #383), and
 *   since the model already announces completion in its own words, the raw XML gives the user nothing new.
 * - <local-command-caveat>...</local-command-caveat> → hasLocalCommandCaveat: true
 * - <command-message>...</command-message>
 * - <command-args>...</command-args>
 * - <local-command-stdout> (only the tag is removed; the content is kept)
 * - <image-summary file="...">...</image-summary> → imageSummaries (only when there are any)
 */
export function parseUserContent(content: string): {
  text: string;
  contexts: Context[];
  commandName?: string;
  hasLocalCommandCaveat?: boolean;
  hasLocalCommandStdout?: boolean;
  imageSummaries?: ImageSummary[];
} {
  const contexts: Context[] = [];

  // Step A: extract the file path from <ide_opened_file> tags
  const openedFilePattern = /<ide_opened_file>([\s\S]*?)<\/ide_opened_file>/g;
  let match;
  while ((match = openedFilePattern.exec(content)) !== null) {
    const ctx = parseOpenedFileTag(match[1]);
    if (ctx) contexts.push(ctx);
  }
  let cleanText = content.replace(openedFilePattern, '');

  // Step B: extract the selection from <ide_selection> tags
  const selectionPattern = /<ide_selection>([\s\S]*?)<\/ide_selection>/g;
  while ((match = selectionPattern.exec(content)) !== null) {
    const ctx = parseSelectionTag(match[1]);
    if (ctx) contexts.push(ctx);
  }
  cleanText = cleanText.replace(selectionPattern, '');

  // Step C: remove <system-reminder> tags (without extracting)
  const systemReminderPattern = /<system-reminder>[\s\S]*?<\/system-reminder>/g;
  cleanText = cleanText.replace(systemReminderPattern, '');

  // Step D: remove <task-notification> tags (without extracting) — see the docstring above
  const taskNotificationPattern = /<task-notification>[\s\S]*?<\/task-notification>/g;
  cleanText = cleanText.replace(taskNotificationPattern, '');

  // Step E: extract the command name from the <command-name> tag (stripping the leading /)
  let commandName: string | undefined;
  const commandMatch = /<command-name>([\s\S]*?)<\/command-name>/.exec(content);
  if (commandMatch) {
    commandName = commandMatch[1].trim().replace(/^\/+/, '');
  }
  cleanText = cleanText.replace(/<command-name>[\s\S]*?<\/command-name>/g, '');

  // Step F: remove <local-command-caveat> tags and set the flag
  const hasLocalCommandCaveat = /<local-command-caveat>/.test(content);
  cleanText = cleanText.replace(/<local-command-caveat>[\s\S]*?<\/local-command-caveat>/g, '');

  // Step G: remove <command-message>, <command-args> tags + content; remove only the <local-command-stdout> tag (keep content)
  const hasLocalCommandStdout = /<local-command-stdout>/.test(content);
  cleanText = cleanText.replace(/<command-message>[\s\S]*?<\/command-message>/g, '');
  cleanText = cleanText.replace(/<command-args>[\s\S]*?<\/command-args>/g, '');
  cleanText = cleanText.replace(/<\/?local-command-stdout>/g, '');

  // Step G2: lift out <image-summary> blocks, the text an image went as
  const imageSummaryPattern = /<image-summary\b([^>]*)>[\s\S]*?<\/image-summary>/g;
  const imageSummaries: ImageSummary[] = [];
  while ((match = imageSummaryPattern.exec(content)) !== null) {
    imageSummaries.push({ file: /\bfile="([^"]*)"/.exec(match[1])?.[1] || 'image', text: match[0] });
  }
  cleanText = cleanText.replace(imageSummaryPattern, '');

  // Step H: if a command was detected, remove the literal /commandName from the remaining text
  if (commandName) {
    cleanText = cleanText.replace(new RegExp(`^\\s*//?${commandName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*`, 'g'), '');
  }

  // Step I: collapse redundant whitespace/newlines
  cleanText = cleanText
    .replace(/\n{3,}/g, '\n\n')
    .trim();

  return {
    text: cleanText, contexts, commandName, hasLocalCommandCaveat, hasLocalCommandStdout,
    ...(imageSummaries.length > 0 ? { imageSummaries } : {}),
  };
}

/**
 * Extract the file path from the content of an <ide_opened_file> tag
 * e.g. "The user opened the file /path/to/file.ts in the IDE. This may or may not be related to the current task."
 */
function parseOpenedFileTag(tagContent: string): Context | null {
  const pathMatch = tagContent.match(/The user opened the file (.+?) in the IDE/);
  if (!pathMatch) return null;

  return {
    type: ContextType.File,
    path: pathMatch[1].trim(),
    content: tagContent.trim(),
  };
}

/**
 * Extract selection info from the content of an <ide_selection> tag
 * e.g. "The user selected the lines 42 to 51 from /path/to/file.ts:\n...code...\n\nThis may or may not be related to the current task."
 */
function parseSelectionTag(tagContent: string): Context | null {
  // Form with a line range
  const rangeMatch = tagContent.match(
    /The user selected the lines (\d+) to (\d+) from (.+?):\n([\s\S]*?)(?:\n\n(?:This may or may not|The user's question refers to this selected code\.)|$)/
  );
  if (rangeMatch) {
    return {
      type: ContextType.Selection,
      path: rangeMatch[3].trim(),
      content: rangeMatch[4].trim(),
      startLine: parseInt(rangeMatch[1], 10),
      endLine: parseInt(rangeMatch[2], 10),
    };
  }

  // Form with only a file path, no line range
  const simpleMatch = tagContent.match(
    /The user selected (?:.*?) (?:in|from) (.+?)(?::\n([\s\S]*?))?(?:\n\nThis may or may not|$)/
  );
  if (simpleMatch) {
    return {
      type: ContextType.Selection,
      path: simpleMatch[1].trim(),
      content: (simpleMatch[2] || tagContent).trim(),
    };
  }

  return null;
}
