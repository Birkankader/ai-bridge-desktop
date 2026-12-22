import { CheckCircleIcon, GiftIcon, TagIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { discountOf, formatTokens, type Campaign, type CampaignFreebie, type ShopItem } from './officeTypes';
import { roomItemSlot } from './room/roomItems';

/** The id a campaign gives a coin of the music box by. */
const COIN = 'coin';

/** A campaign's last day in words, read as a day of the office and not as a moment. */
export function lastDay(until: string, locale: string): string {
  const [year, month, day] = until.split('-').map(Number);
  return new Date(year, month - 1, day).toLocaleDateString(locale, { day: 'numeric', month: 'long' });
}

/** What a thing of the shop costs: its price now and, while a campaign makes it cheaper, the old one struck through. */
export function Price({ item, locale }: { item: Pick<ShopItem, 'price' | 'was'>; locale: string }) {
  const { t } = useTranslation('office');
  const price = item.price <= 0 ? t('shop.free') : t('shop.price', { price: formatTokens(item.price, locale) });
  if (discountOf(item) === null) return <>{price}</>;
  const was = formatTokens(item.was ?? 0, locale);
  return (
    <>
      <span className="sr-only">{t('campaign.was', { price: was })} </span>
      <s className="me-1 text-text-tertiary" aria-hidden="true">{was}</s>
      <span className="font-semibold text-text-primary">{price}</span>
    </>
  );
}

/** The mark on the picture of a thing a campaign makes cheaper. */
export function DiscountBadge({ item }: { item: Pick<ShopItem, 'price' | 'was'> }) {
  const { t } = useTranslation('office');
  const percent = discountOf(item);
  if (percent === null) return null;
  return (
    <span className="absolute bottom-1 start-1 rounded-full bg-[#c0302f] px-1.5 py-px text-2xs font-semibold tabular-nums text-white">
      {t('campaign.off', { percent })}
    </span>
  );
}

function Freebie({ freebie, spent, locale }: { freebie: CampaignFreebie; spent: number; locale: string }) {
  const { t } = useTranslation('office');
  const { item, at, got } = freebie;
  const name = item === COIN ? t('campaign.coin') : t(`shop.items.${item}`, { defaultValue: item });
  const tokens = (n: number) => formatTokens(n, locale);
  const done = Math.min(spent, at);
  return (
    <li className="space-y-1" data-freebie={item}>
      <p className="m-0 flex items-start gap-1.5 text-xs text-text-primary">
        {got
          ? <CheckCircleIcon className="mt-px h-4 w-4 shrink-0 text-[#3fb468]" aria-hidden="true" />
          : <GiftIcon className="mt-px h-4 w-4 shrink-0 text-text-tertiary" aria-hidden="true" />}
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span>
          <span className="block text-caption tabular-nums text-text-secondary">
            {got
              ? t(roomItemSlot(item) ? 'campaign.gotRoom' : 'campaign.got')
              : done < at ? t('campaign.progress', { spent: tokens(done), at: tokens(at) }) : t('campaign.coming')}
          </span>
        </span>
      </p>
      {!got && done < at && (
        <div className="ms-[22px] h-1 overflow-hidden rounded-full bg-surface-sunken" aria-hidden="true">
          <div className="h-full rounded-full bg-[#c0302f]" style={{ width: `${Math.floor((done / at) * 100)}%` }} />
        </div>
      )}
    </li>
  );
}

/** The campaigns that run now: what each takes off, until when, and what it gives and how far the user is. */
export function CampaignCards({ campaigns, locale }: { campaigns: readonly Campaign[] | undefined; locale: string }) {
  const { t } = useTranslation('office');
  if (!campaigns || campaigns.length === 0) return null;
  return (
    <>
      {campaigns.map(campaign => (
        <section
          key={campaign.id}
          aria-label={campaign.name}
          className="rounded-[12px] border border-[#c0302f]/40 bg-[#c0302f]/10 p-3"
          data-campaign={campaign.id}
        >
          <h3 className="m-0 flex items-start gap-2 text-sm font-semibold text-text-primary">
            <TagIcon className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
            <span className="min-w-0 break-words">{campaign.name}</span>
          </h3>
          {campaign.percent > 0 && (
            <p className="m-0 mt-1 text-xs text-text-secondary">{t('campaign.discount', { percent: campaign.percent })}</p>
          )}
          {campaign.until && (
            <p className="m-0 mt-0.5 text-caption text-text-secondary">{t('campaign.until', { day: lastDay(campaign.until, locale) })}</p>
          )}
          {campaign.freebies.length > 0 && (
            <ul className="m-0 mt-2 list-none space-y-2 border-t border-[#c0302f]/25 p-0 pt-2" aria-label={t('campaign.freebies')}>
              {campaign.freebies.map(freebie => (
                <Freebie key={freebie.item} freebie={freebie} spent={campaign.spent} locale={locale} />
              ))}
            </ul>
          )}
        </section>
      ))}
    </>
  );
}
