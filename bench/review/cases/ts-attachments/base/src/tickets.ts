export interface Ticket {
  id: string;
  customerId: string;
  subject: string;
}

export interface TicketStore {
  find(id: string): Promise<Ticket | undefined>;
}
