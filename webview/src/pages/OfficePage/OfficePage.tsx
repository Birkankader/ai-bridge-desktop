import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BuildingOffice2Icon, Cog6ToothIcon, PowerIcon } from '@heroicons/react/24/outline';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useSettings } from '@/contexts/SettingsContext';
import { useStaticDocumentTitle } from '@/hooks';
import { useTheme } from '@/hooks/useTheme';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { SettingKey } from '@/types/settings';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { ArrangePanel } from './ArrangePanel';
import { Leaderboard } from './Leaderboard';
import { chatBlock, OfficeChat } from './OfficeChat';
import { OfficeRoom, type ArrangeRequest } from './OfficeRoom';
import { LookPanel } from './LookPanel';
import { useRoomMotion } from './motion';
import { MotionNote } from './MotionNote';
import {
  clockOffsetOf,
  formatTokens,
  keepsArranging,
  keepsLooks,
  readShop,
  roomPeople,
  stateCounts,
  withArrangement,
  withLook,
  withPreview,
  type OfficePerson,
  type OfficeView,
  type ShopItem,
} from './officeTypes';
import type { ArrangeHandle, ArrangeListener } from './room/arrange';
import { deskKey, PLACES } from './room/desk';
import type { DeskSlot } from './room/items';
import { compactArrangement, sameArrangement, type DeskArrangement } from './room/places';
import { lookKey, readChoice, type LookChoice } from './room/look';
import type { OfficeScene, PersonLabel } from './room/OfficeScene';
import { ShopPanel } from './ShopPanel';
import { useOffice } from './useOffice';
import { useOfficeChat, type OfficeChatMessage } from './useOfficeChat';

type AsideTab = 'office' | 'shop' | 'look';

const DOT: Record<OfficePerson['state'], string> = {
  working: 'bg-[#3fb468]',
  idle: 'bg-[#f0b43a]',
  offline: 'bg-text-tertiary/50',
};

/** A time of day, or a day and time when it was not today. */
function whenLabel(ms: number, locale: string, now: number): string {
  const date = new Date(ms);
  const sameDay = new Date(now).toDateString() === date.toDateString();
  try {
    return new Intl.DateTimeFormat(locale, sameDay
      ? { hour: '2-digit', minute: '2-digit' }
      : { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(date);
  } catch {
    return date.toLocaleString();
  }
}

function StatusLine({ view }: { view: OfficeView }) {
  const { t } = useTranslation('office');
  const phase = view.status.phase;
  const tone = phase === 'connected' ? 'bg-[#3fb468]' : phase === 'unreachable' ? 'bg-status-error' : 'bg-text-tertiary/50';
  return (
    <p className="m-0 flex items-start gap-2 text-xs text-text-secondary" role="status">
      <span className={`mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full ${tone}`} aria-hidden="true" />
      <span className="min-w-0" title={view.status.error ?? undefined}>
        {t(`status.${phase}`)}
        {view.notice && <span className="mt-1 block text-status-error">{view.notice}</span>}
      </span>
    </p>
  );
}

/** What stands over the room while there is no office to sit in: off, or no server address. */
function RoomCard({ view, onTurnOn, busy }: { view: OfficeView; onTurnOn: () => void; busy: boolean }) {
  const { t } = useTranslation('office');
  const off = !view.enabled;
  if (!off && view.status.phase !== 'noServer') return null;
  const key = off ? 'off' : 'noServer';
  return (
    <div className="pointer-events-none absolute inset-0 flex items-center justify-center p-6">
      <div className="pointer-events-auto w-full max-w-sm space-y-3 rounded-[14px] border border-border-subtle bg-surface-overlay/95 p-5 shadow-token-lg backdrop-blur-sm">
        <div className="flex items-center gap-2">
          <BuildingOffice2Icon className="h-5 w-5 text-text-tertiary" aria-hidden="true" />
          <h2 className="m-0 text-base font-semibold text-text-primary">{t(`${key}.title`)}</h2>
        </div>
        <p className="m-0 text-sm leading-relaxed text-text-secondary">{t(`${key}.body`)}</p>
        <div className="flex justify-end">
          {off ? (
            <Button variant="primary" size="lg" onClick={onTurnOn} disabled={busy}>
              <PowerIcon className="h-4 w-4" aria-hidden="true" />{t('off.turnOn')}
            </Button>
          ) : (
            <Button variant="line" size="lg" onClick={() => void openSettingsAt(Route.SETTINGS_SYSTEM)}>
              <Cog6ToothIcon className="h-4 w-4" aria-hidden="true" />{t('noServer.open')}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * The office: a small room where everyone on the same office server sits at a desk, working,
 * around or asleep, and beside it the daily token leaderboard. Global, like the Board.
 */
export function OfficePage() {
  const { t, i18n } = useTranslation('office');
  useStaticDocumentTitle(t('title'));
  const { view, update, buy, equip, updateLook, arrange } = useOffice();
  const { isDark } = useTheme();
  const { settings } = useSettings();
  // Still with reduced motion or low-resource mode, unless Play anyway was chosen on this computer.
  const motion = useRoomMotion(settings[SettingKey.LOW_RESOURCE_MODE] === true);
  const still = motion.still;
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<AsideTab>('office');
  const [preview, setPreview] = useState<ShopItem | null>(null);
  const [lookDraft, setLookDraft] = useState<LookChoice | null>(null);
  // Arranging the user's own desk: whether it is on, the room's handle on it, what stands on it, which
  // thing is chosen, where everything stands now, and what was just kept until the view says it too.
  const [arranging, setArranging] = useState(false);
  const [handle, setHandle] = useState<ArrangeHandle | null>(null);
  const [slots, setSlots] = useState<DeskSlot[]>([]);
  const [chosen, setChosen] = useState<DeskSlot | null>(null);
  const [placed, setPlaced] = useState<DeskArrangement>({});
  const [kept, setKept] = useState<DeskArrangement | null>(null);
  const [arrangeBusy, setArrangeBusy] = useState(false);
  const [arrangeError, setArrangeError] = useState<string | null>(null);
  const locale = i18n.language;
  const shop = readShop(view);
  const connected = view?.enabled === true && view.status.phase === 'connected';

  // A new list only when someone came, left, or changed state, name, desk or look, so the room is
  // not told the same thing at every push.
  const peopleKey = JSON.stringify(roomPeople(view)
    .map(p => [p.id, p.name, p.state, p.since ?? 0, p.you === true, deskKey(p.desk, p.arrangement), lookKey(p.look), p.seat ?? -1]));
  const people = useMemo(() => roomPeople(view), [peopleKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const counts = stateCounts(people);
  // In the shop the chosen item stands on the user's own desk until they choose another; on the
  // figure tab the user's own figure wears the look being edited.
  const shown = useMemo(() => {
    const base = tab === 'shop' ? withPreview(people, preview) : tab === 'look' ? withLook(people, lookDraft) : people;
    return kept ? withArrangement(base, kept) : base;
  }, [people, preview, lookDraft, tab, kept]);
  const mine = people.find(person => person.you);
  const me = mine?.id ?? null;
  const savedArrangement = mine?.arrangement;
  // A server that keeps arrangements, and the user in its room. Losing the connection for a while ends
  // nothing (Save then says why it cannot); the office turned off or its address gone does.
  const keepsDesk = keepsArranging(view) && me !== null;
  const canArrange = connected && keepsDesk;
  const dirty = !sameArrangement(compactArrangement(savedArrangement ?? {}, PLACES), placed);

  // The room calls these while the desk is arranged; they are made once.
  const listener = useMemo<ArrangeListener>(() => ({
    start: (things, arrangement) => {
      setSlots(things);
      setPlaced(arrangement);
    },
    select: setChosen,
    change: setPlaced,
    end: () => setArranging(false),
  }), []);
  const request = useMemo<ArrangeRequest | null>(
    () => (arranging && me ? { id: me, listener, onHandle: setHandle } : null),
    [arranging, me, listener],
  );

  const startArranging = () => {
    setPreview(null);
    setChosen(null);
    setSlots([]);
    setKept(null);
    setArrangeError(null);
    setArranging(true);
  };
  const cancelArranging = useCallback(() => {
    setArranging(false);
    setArrangeError(null);
  }, []);
  const saveArranging = async () => {
    if (!handle) return;
    if (!connected) {
      setArrangeError(t('arrange.notConnected'));
      return;
    }
    const next = handle.arrangement();
    setArrangeBusy(true);
    setArrangeError(null);
    try {
      const outcome = await arrange(next);
      if (outcome.refused) {
        setArrangeError(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
      } else {
        setKept(next);
        setArranging(false);
      }
    } catch (error) {
      setArrangeError(error instanceof Error ? error.message : String(error));
    } finally {
      setArrangeBusy(false);
    }
  };

  // What was kept stands in the room until the view has it too; then the view is the truth again.
  useEffect(() => {
    if (kept && !arranging && sameArrangement(kept, savedArrangement)) setKept(null);
  }, [kept, arranging, savedArrangement]);
  // Without an office server that keeps it there is nothing to keep it on.
  useEffect(() => {
    if (keepsDesk) return;
    setArranging(false);
    setKept(null);
  }, [keepsDesk]);
  // What is said in the office shows as a bubble over the speaker; the scene leaves out anyone
  // who is not in the room.
  const scene = useRef<OfficeScene | null>(null);
  const onScene = useCallback((drawn: OfficeScene | null) => { scene.current = drawn; }, []);
  const onChat = useCallback((message: OfficeChatMessage) => { scene.current?.say(message.user, message.text); }, []);
  const { say } = useOfficeChat(onChat);

  const label = useCallback((person: OfficePerson): PersonLabel => {
    const name = person.you ? t('youName', { name: person.name }) : person.name;
    const state = t(`states.${person.state}`);
    const title = person.since
      ? t(`personTitle.${person.state}`, { name: person.name, time: whenLabel(person.since, locale, Date.now()) })
      : t('personTitle.noTime', { name: person.name, state });
    return { name, title };
  }, [t, locale]);

  const turnOn = () => {
    setBusy(true);
    void update({ enabled: true, informed: true }).catch(() => undefined).finally(() => setBusy(false));
  };

  const sorted = useMemo(() => {
    const order = { working: 0, idle: 1, offline: 2 } as const;
    return [...people].sort((a, b) => (a.you ? -1 : b.you ? 1 : 0)
      || order[a.state] - order[b.state]
      || a.name.localeCompare(b.name, locale));
  }, [people, locale]);

  const today = view ? view.today.input + view.today.output : 0;

  return (
    <div className="flex h-full flex-col bg-surface-base">
      <PageHeader title={t('title')} />
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <div className="relative min-h-[280px] min-w-0 flex-1">
          <OfficeRoom people={shown} night={isDark} still={still} label={label} focus={tab === 'office' ? null : me} onScene={onScene} arrange={tab === 'shop' ? request : null} clockOffset={clockOffsetOf(view)} />
          <MotionNote motion={motion} onPlayAnyway={motion.setPlayAnyway} />
          {view && <RoomCard view={view} onTurnOn={turnOn} busy={busy} />}
          <OfficeChat blocked={chatBlock(view)} say={say} />
        </div>
        <aside className="flex max-h-[45%] shrink-0 flex-col gap-5 overflow-y-auto border-t border-border-default bg-surface-sunken p-4 md:max-h-none md:w-[320px] md:border-s md:border-t-0">
          <Tabs
            items={[
              { id: 'office', label: t('tabs.office') },
              { id: 'shop', label: t('tabs.shop') },
              { id: 'look', label: t('tabs.look') },
            ]}
            value={tab}
            onSelect={next => {
              setTab(next);
              if (next !== 'shop') {
                setPreview(null);
                cancelArranging();
              }
              if (next !== 'look') setLookDraft(null);
            }}
            label={t('tabs.label')}
            look="segmented"
            size="sm"
            fill
          />
          {tab === 'look' ? (
            <LookPanel
              id={me ?? view?.me.id ?? ''}
              saved={readChoice(view?.look)}
              connected={connected}
              night={isDark}
              keepsLooks={keepsLooks(view)}
              draft={lookDraft}
              onDraft={setLookDraft}
              save={updateLook}
            />
          ) : tab === 'shop' && arranging ? (
            <ArrangePanel
              handle={handle}
              slots={slots}
              selected={chosen}
              dirty={dirty}
              busy={arrangeBusy}
              error={arrangeError}
              onSave={() => void saveArranging()}
              onCancel={cancelArranging}
            />
          ) : tab === 'shop' ? (
            <ShopPanel
              shop={shop}
              connected={connected}
              night={isDark}
              locale={locale}
              selected={preview}
              onSelect={setPreview}
              buy={buy}
              equip={equip}
              onArrange={canArrange ? startArranging : undefined}
            />
          ) : (
            <>
              {view && (
                <div className="space-y-2">
                  <StatusLine view={view} />
                  <p className="m-0 text-xs text-text-secondary">
                    {t('counts', counts)}
                  </p>
                  {view.enabled && (
                    <p className="m-0 text-xs text-text-secondary">
                      {t('today', { tokens: formatTokens(today, locale) })}
                    </p>
                  )}
                </div>
              )}
              <Leaderboard board={view?.enabled ? view.leaderboard : null} locale={locale} />
              <section aria-labelledby="office-people-title" className="space-y-2">
                <h2 id="office-people-title" className="m-0 text-sm font-semibold text-text-primary">{t('people.title')}</h2>
                {sorted.length === 0 ? (
                  <p className="text-xs text-text-tertiary">{t('people.empty')}</p>
                ) : (
                  <ul className="m-0 list-none space-y-0.5 p-0">
                    {sorted.map(person => {
                      const { name, title } = label(person);
                      return (
                        <li key={person.id} className="flex items-center gap-2 rounded-[6px] px-1.5 py-1 text-xs text-text-secondary" title={title}>
                          <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${DOT[person.state]}`} aria-hidden="true" />
                          <span className={`min-w-0 flex-1 truncate ${person.you ? 'font-semibold text-text-primary' : ''}`}>{name}</span>
                          <span className="shrink-0 text-text-tertiary">{t(`states.${person.state}`)}</span>
                        </li>
                      );
                    })}
                  </ul>
                )}
                {view?.enabled && view.status.phase !== 'connected' && people.length === 1 && (
                  <p className="text-caption text-text-tertiary">{t('room.alone')}</p>
                )}
              </section>
            </>
          )}
        </aside>
      </div>
    </div>
  );
}
