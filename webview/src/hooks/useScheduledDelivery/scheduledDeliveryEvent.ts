/** Local UI provenance only; never written into the provider's message DTOs. */
export const SCHEDULED_DELIVERY_USER_EVENT = 'acme:scheduled-delivery-user';

export interface ScheduledDeliveryUserDetail {
  sessionId: string;
  scheduleId: string;
  userUuid: string;
}
