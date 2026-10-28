import { describe, expect, it } from 'vitest';
import { resources } from './allCatalogs';

/**
 * The Turkish copy of the workspace boards (docs/desktop/design, 2C and 2G) is the reference the
 * other languages are translated from. The parity test proves every locale has the keys; this pins
 * the words the boards draw.
 */
const tr = resources.tr.workspaces as {
  dialog: Record<string, string>;
  picker: Record<string, string>;
  rail: Record<string, string>;
  harness: Record<string, string>;
};

describe('Turkish workspace copy matches the boards', () => {
  it('2C names the two project fields "Ana proje" and "Bağlı projeler"', () => {
    expect(tr.dialog.main).toBe('Ana proje');
    expect(tr.dialog.linkedLabel).toBe('Bağlı projeler');
  });

  it('2G draws the picker search field, the membership lines and the footnote', () => {
    expect(tr.picker.search).toBe('Alan veya proje ara');
    expect(tr.picker.membership_one.replace('{{names}}', 'AI Bridge ve site')).toBe('Alan: AI Bridge ve site');
    expect(tr.picker.membership_other.replace('{{names}}', 'AI Bridge ve site, Site ve postkit')).toBe(
      'Alanlar: AI Bridge ve site, Site ve postkit',
    );
    expect(tr.picker.chats_other.replace('{{count}}', '4')).toBe('4 sohbet');
    expect(tr.picker.note).toBe(
      'Bir proje birden çok çalışma alanında olabilir. Sohbetler başladıkları alanda listelenir; projeyi tek başına açınca yalnızca kendi sohbetleri görünür.',
    );
  });

  it('2G heads the chats of a workspace window "Bu alandaki sohbetler"', () => {
    expect(tr.rail.workspaceChats).toBe('Bu alandaki sohbetler');
  });
});

describe('every locale says that linked projects are used only with Claude Code', () => {
  it.each(Object.keys(resources))('%s', (locale) => {
    const sentence = (resources[locale].workspaces as { harness: Record<string, string> }).harness.linkedProjectsClaudeOnly;
    expect(sentence).toBeTruthy();
    expect(sentence).toContain('Claude Code');
  });
});
