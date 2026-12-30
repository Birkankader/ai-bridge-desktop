/** Where a check of the inbox stands, or how the last one ended. */
export type MailPhase = 'off' | 'waiting' | 'checking' | 'ok' | 'noOutlook' | 'noModel' | 'failed';

/** One mail as the core keeps it: what a model said of it and what became of it, never its text. */
export interface MailEntry {
  id: string;
  /** When it came, in milliseconds. */
  received: number;
  from: string;
  /** The sender's e-mail address, when Outlook knows it. */
  address?: string;
  subject: string;
  /** Absent for a private mail and for one the model gave no summary of. */
  summary?: string;
  needsReply: boolean;
  /** What the sender wants to know or have done. */
  ask?: string;
  /** Until when, in the mail's own words. */
  due?: string;
  /** Marked private or protected in Outlook: its text was not read. */
  private: boolean;
  /** Answered in Outlook. */
  answered: boolean;
  /** Taken off the waiting list by the user. */
  done: boolean;
  /** No longer in the inbox. */
  gone: boolean;
  /** The reply that waits for the user: the model's, or theirs once they changed it. */
  draft?: string;
  /** Who the reply goes to, when that is not the sender. */
  replyTo?: string;
  /** The rule of the user's list that keeps this mail, which waits, without a draft. */
  noDraftRule?: string;
  /** The user sent the reply from here. */
  replied?: boolean;
}

/** The answer of `GET_MAIL` and the payload of `MAIL_CHANGED`. */
export interface MailView {
  /** Whether this computer can read a mailbox at all: Windows, with classic Outlook. */
  supported: boolean;
  enabled: boolean;
  everyMinutes: number;
  /** Why the choices could not be read; mail is off then. */
  notice: string | null;
  status: { phase: MailPhase; error: string | null; checkedAt: number | null };
  /** The mail a reply is being written to. Absent from an older core. */
  drafting?: string | null;
  /** The senders no reply is drafted for: a name, an address or `@` and a domain. */
  noDraftFor: string[];
  /** How many mails wait for the user's answer. */
  waiting: number;
  mails: MailEntry[];
  /** The model a mail's text goes to and the host of its provider; null while none is connected. */
  model: { name: string; host: string | null } | null;
}

/** Whether the mail still waits for the user's answer, as the core counts them (`Entry::waits`). */
export function waits(mail: MailEntry): boolean {
  return mail.needsReply && !mail.answered && !mail.done && !mail.gone;
}
